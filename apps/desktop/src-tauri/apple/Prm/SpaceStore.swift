// Space on the iPhone (plan space, phase 4): what the share extension, the shortcut "In Space
// erfassen" and the widget share with the app. Compiled into the app, the widget and the share
// extension (apple/Extensions/project.yml), so it needs Foundation only.
//
// Nothing here talks to a server: a capture becomes its own file in `space/inbox/` of the app
// group, which the page takes the next time UwUMail is open (src/ios_space.rs) and keeps until
// `Space/capture` went through. One file each, written at once, so the app, the extension and the
// shortcut never write into or delete each other's captures. The page writes `space/today.json` for the widget.

import Foundation

enum SpaceStore {
    /// As long as `Space/capture` takes.
    static let maxText = 100_000

    struct Today: Decodable {
        let date: String
        let tasks: [String]
    }

    static var folder: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.app.uwumail")?
            .appendingPathComponent("space", isDirectory: true)
    }

    /// Saves a capture for the page. Throws only when the app group can't be written.
    static func save(_ text: String) throws {
        let text = String(text.trimmingCharacters(in: .whitespacesAndNewlines).prefix(maxText))
        guard !text.isEmpty else { return }
        guard let inbox = folder?.appendingPathComponent("inbox", isDirectory: true) else {
            throw CocoaError(.fileWriteNoPermission)
        }
        try FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
        // Named by time first, so the page takes them oldest first.
        let millis = String(format: "%013lld", Int64(Date().timeIntervalSince1970 * 1000))
        let name = "\(millis)-\(UUID().uuidString).json"
        try JSONSerialization.data(withJSONObject: ["text": text])
            .write(to: inbox.appendingPathComponent(name), options: .atomic)
    }

    /// Today's open tasks as the page handed them over; empty when they're from another day.
    static func today() -> [String]? {
        guard let file = folder?.appendingPathComponent("today.json"),
              let data = try? Data(contentsOf: file),
              let today = try? JSONDecoder().decode(Today.self, from: data) else { return nil }
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return today.date == formatter.string(from: Date()) ? today.tasks : []
    }
}
