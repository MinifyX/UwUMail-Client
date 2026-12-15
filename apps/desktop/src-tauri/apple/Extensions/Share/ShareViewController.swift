// "Chat importieren" in the share sheet (plan prm-channels §6.2, §7): copies one chat export
// (a text file or a zip) into the app group's `prm/inbox/`. The next time UwUMail is open, the
// page takes it (src/ios_prm.rs) and asks which channel it belongs to; nothing is sent from here.

import UIKit
import UniformTypeIdentifiers

@objc(ShareViewController)
final class ShareViewController: UIViewController {
    private let label = UILabel()
    /// The share sheet's limit for a chat export (plan §13).
    private let maxBytes = 50 * 1024 * 1024

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        label.numberOfLines = 0
        label.textAlignment = .center
        label.font = .preferredFont(forTextStyle: .headline)
        label.adjustsFontForContentSizeCategory = true
        label.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(label)
        NSLayoutConstraint.activate([
            label.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            label.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            label.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
        ])
        label.text = NSLocalizedString("SHARE_SAVING", comment: "")
        Task { await save() }
    }

    private func provider() -> (NSItemProvider, UTType)? {
        let items = extensionContext?.inputItems as? [NSExtensionItem] ?? []
        for provider in items.flatMap({ $0.attachments ?? [] }) {
            for type in [UTType.zip, UTType.plainText] where provider.hasItemConformingToTypeIdentifier(type.identifier) {
                return (provider, type)
            }
        }
        return nil
    }

    private func save() async {
        var message = NSLocalizedString("SHARE_FAILED", comment: "")
        if let (provider, type) = provider(),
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
