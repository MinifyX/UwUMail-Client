// UwUMail in the share sheet. Two ways in, the person picks:
// - "In Space" (plan space, phase 4): shared text or links become a note in the Space inbox. They
//   are saved in the app group first (apple/Prm/SpaceStore.swift) and sent by UwUMail the next
//   time it is open, so nothing is lost offline.
// - "Chat importieren" (plan prm-channels §6.2, §7): copies one chat export (a text file or a zip)
//   into the app group's `prm/inbox/`. The next time UwUMail is open, the page takes it
//   (src/ios_prm.rs) and asks which channel it belongs to.
// Nothing is sent from here.

import UIKit
import UniformTypeIdentifiers

@objc(ShareViewController)
final class ShareViewController: UIViewController {
    private let label = UILabel()
    private let buttons = UIStackView()
    /// The share sheet's limit for a chat export (plan prm-channels §13).
    private let maxBytes = 50 * 1024 * 1024

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        label.numberOfLines = 0
        label.textAlignment = .center
        label.font = .preferredFont(forTextStyle: .headline)
        label.adjustsFontForContentSizeCategory = true
        buttons.axis = .vertical
        buttons.spacing = 12
        let stack = UIStackView(arrangedSubviews: [label, buttons])
        stack.axis = .vertical
        stack.spacing = 24
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            stack.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
        ])
        label.text = NSLocalizedString("SHARE_CHOOSE", comment: "")
        if !texts().isEmpty {
            addButton("SHARE_SPACE", filled: true) { [weak self] in await self?.saveToSpace() }
        }
        if chat() != nil {
            addButton("SHARE_CHAT", filled: false) { [weak self] in await self?.importChat() }
        }
        addButton("SHARE_CANCEL", filled: false) { [weak self] in
            self?.extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
        }
    }

    private func addButton(_ key: String, filled: Bool, action: @escaping () async -> Void) {
        var config: UIButton.Configuration = filled ? .filled() : .gray()
        config.title = NSLocalizedString(key, comment: "")
        config.buttonSize = .large
        config.cornerStyle = .capsule
        let button = UIButton(configuration: config, primaryAction: UIAction { [weak self] _ in
            self?.buttons.isHidden = true
            Task { await action() }
        })
        buttons.addArrangedSubview(button)
    }

    private var attachments: [NSItemProvider] {
        (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
    }

    /// What can go into Space: links and text, no zips.
    private func texts() -> [(NSItemProvider, UTType)] {
        attachments.filter { !$0.hasItemConformingToTypeIdentifier(UTType.zip.identifier) }.compactMap { provider in
            [UTType.url, UTType.plainText].first { provider.hasItemConformingToTypeIdentifier($0.identifier) }
                .map { (provider, $0) }
        }
    }

    /// The chat export, if what was shared can be one.
    private func chat() -> (NSItemProvider, UTType)? {
        for provider in attachments {
            for type in [UTType.zip, UTType.plainText] where provider.hasItemConformingToTypeIdentifier(type.identifier) {
                return (provider, type)
            }
        }
        return nil
    }

    private func saveToSpace() async {
        label.text = NSLocalizedString("SHARE_SAVING_SPACE", comment: "")
        var parts: [String] = []
        for (provider, type) in texts() {
            if let text = await load(provider, type) { parts.append(text) }
        }
        let text = parts.joined(separator: "\n")
        var message = NSLocalizedString("SHARE_SPACE_FAILED", comment: "")
        if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, (try? SpaceStore.save(text)) != nil {
            message = NSLocalizedString("SHARE_SPACE_DONE", comment: "")
        }
        await finish(message)
    }

    /// A link's address, or the text (also from a small text file).
    private func load(_ provider: NSItemProvider, _ type: UTType) async -> String? {
        let item = try? await provider.loadItem(forTypeIdentifier: type.identifier)
        switch item {
        case let url as URL where url.isFileURL:
            guard let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize, size <= SpaceStore.maxText * 4
            else { return nil }
            return try? String(contentsOf: url, encoding: .utf8)
        case let url as URL:
            return url.absoluteString
        case let text as String:
            return text
        case let data as Data:
            // Mends a character the cut splits.
            return String(decoding: data.prefix(SpaceStore.maxText * 4), as: UTF8.self)
        default:
            return nil
        }
    }

    private func importChat() async {
        label.text = NSLocalizedString("SHARE_SAVING", comment: "")
        var message = NSLocalizedString("SHARE_FAILED", comment: "")
        if let (provider, type) = chat(),
           let inbox = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.app.uwumail")?
               .appendingPathComponent("prm/inbox", isDirectory: true) {
            let name = provider.suggestedName.map { $0.replacingOccurrences(of: "/", with: "_") } ?? "chat"
            let filename = type == .zip ? (name.hasSuffix(".zip") ? name : name + ".zip")
                : (name.hasSuffix(".txt") ? name : name + ".txt")
            let target = inbox.appendingPathComponent("\(UUID().uuidString)-\(filename)")
            if await copy(provider, type, to: target, in: inbox) {
                message = NSLocalizedString("SHARE_DONE", comment: "")
            }
        }
        await finish(message)
    }

    private func finish(_ message: String) async {
        label.text = message
        try? await Task.sleep(nanoseconds: 1_600_000_000)
        extensionContext?.completeRequest(returningItems: nil)
    }

    private func copy(_ provider: NSItemProvider, _ type: UTType, to target: URL, in inbox: URL) async -> Bool {
        await withCheckedContinuation { done in
            _ = provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, _ in
                guard let url,
                      let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize, size <= self.maxBytes
                else { return done.resume(returning: false) }
                do {
                    try FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
                    try FileManager.default.copyItem(at: url, to: target)
                    done.resume(returning: true)
                } catch {
                    done.resume(returning: false)
                }
            }
        }
    }
}
