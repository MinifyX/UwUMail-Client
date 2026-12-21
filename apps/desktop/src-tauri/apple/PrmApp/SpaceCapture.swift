// Space on the iPhone (plan space, phase 4), app only: the shortcut "In Space erfassen" (also for
// the Action button) and dictation with the phone's own speech recognition, which src/ios_space.rs
// calls through the C functions below.

import AppIntents
import AVFoundation
import Speech
import WidgetKit

/// "In Space erfassen": the text is saved on the phone first and sent when UwUMail is next open.
struct CaptureInSpaceIntent: AppIntent {
    static let title: LocalizedStringResource = "Capture in Space"
    static let description = IntentDescription("Saves a note in UwUMail's Space inbox.")
    static let openAppWhenRun = false

    @Parameter(title: "Text", requestValueDialog: "What do you want to capture?")
    var text: String

    func perform() async throws -> some IntentResult & ProvidesDialog {
        try SpaceStore.save(text)
        return .result(dialog: "Saved in Space.")
    }
}

@_cdecl("uwu_space_widgets_reload")
public func uwuSpaceWidgetsReload() {
    WidgetCenter.shared.reloadTimelines(ofKind: "app.uwumail.space")
}

@_cdecl("uwu_dictation_available")
public func uwuDictationAvailable(_ language: UnsafePointer<CChar>) -> Bool {
    SFSpeechRecognizer(locale: Locale(identifier: String(cString: language)))?.supportsOnDeviceRecognition ?? false
}

public typealias DictationDone = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>?) -> Void

/// Calls `done` exactly once: with the text, or with nil when nothing was understood.
@_cdecl("uwu_dictate")
public func uwuDictate(_ language: UnsafePointer<CChar>, _ context: UnsafeMutableRawPointer?, _ done: DictationDone) {
    let locale = Locale(identifier: String(cString: language))
    Dictation.shared.start(locale) { text in
        if let text { text.withCString { done(context, $0) } } else { done(context, nil) }
    }
}

@_cdecl("uwu_dictate_stop")
public func uwuDictateStop() {
    Dictation.shared.stop()
}

/// One dictation at a time; all state on the main queue. The audio is never stored.
final class Dictation {
    static let shared = Dictation()
    private let engine = AVAudioEngine()
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var finish: ((String?) -> Void)?
    private var heard: String?
    /// Whether the microphone tap is in, which `end` takes out even when listening failed half way.
    private var tapped = false
    /// The audio session as it was before listening; the WebView's audio plays again with it.
    private var before: (AVAudioSession.Category, AVAudioSession.Mode, AVAudioSession.CategoryOptions)?

    func start(_ locale: Locale, finish: @escaping (String?) -> Void) {
        DispatchQueue.main.async {
            self.end()
            self.finish = finish
            SFSpeechRecognizer.requestAuthorization { status in
                AVAudioApplication.requestRecordPermission { granted in
                    DispatchQueue.main.async {
                        // On the phone only: without an on-device model there is no dictation.
                        guard self.finish != nil, status == .authorized, granted,
                              let recognizer = SFSpeechRecognizer(locale: locale),
                              recognizer.supportsOnDeviceRecognition, recognizer.isAvailable
                        else { return self.end() }
                        do { try self.listen(recognizer) } catch { self.end() }
                    }
                }
            }
        }
    }

    private func listen(_ recognizer: SFSpeechRecognizer) throws {
        let session = AVAudioSession.sharedInstance()
        before = before ?? (session.category, session.mode, session.categoryOptions)
        try session.setCategory(.record, mode: .measurement, options: .duckOthers)
        try session.setActive(true, options: .notifyOthersOnDeactivation)
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        self.request = request
        let input = engine.inputNode
        input.installTap(onBus: 0, bufferSize: 1024, format: input.outputFormat(forBus: 0)) { buffer, _ in
            request.append(buffer)
        }
        tapped = true
        engine.prepare()
        try engine.start()
        heard = nil
        task = recognizer.recognitionTask(with: request) { result, error in
            DispatchQueue.main.async {
                guard self.request === request else { return }
                if let result { self.heard = result.bestTranscription.formattedString }
                if error != nil || result?.isFinal == true { self.end() }
            }
        }
    }

    /// Stops listening (there is no stop at a pause); the recognizer then hands over the final text.
    func stop() {
        DispatchQueue.main.async {
            guard let request = self.request else { return self.end() }
            self.engine.stop()
            self.engine.inputNode.removeTap(onBus: 0)
            self.tapped = false
            request.endAudio()
        }
    }

    private func end() {
        if engine.isRunning { engine.stop() }
        // Also when listening failed after the tap went in: a second tap on the bus would crash.
        if tapped { engine.inputNode.removeTap(onBus: 0) }
        tapped = false
        request?.endAudio()
        task?.finish()
        request = nil
        task = nil
        let session = AVAudioSession.sharedInstance()
        try? session.setActive(false, options: .notifyOthersOnDeactivation)
        if let before {
            try? session.setCategory(before.0, mode: before.1, options: before.2)
            self.before = nil
        }
        let finish = self.finish
        let text = heard?.trimmingCharacters(in: .whitespacesAndNewlines)
        self.finish = nil
        heard = nil
        finish?(text?.isEmpty == false ? text : nil)
    }
}
