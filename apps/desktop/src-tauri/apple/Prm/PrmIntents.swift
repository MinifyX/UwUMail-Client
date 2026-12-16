// PRM 2 on the iPhone (plan prm-channels §7): the shortcuts "Kontakt mit … festhalten" and
// "Gerade gesprochen", and the widget's buttons. Compiled into the app (scripts/ios-build.sh adds
// this folder to the generated project) and into the widget extension (apple/Extensions).
//
// Nothing here talks to a server. The page writes `prm/snapshot.json` into the app group
// (src/ios_prm.rs); a check-in becomes a line in `prm/queue.jsonl`, which the page sends with
// `Prm/checkIn` the next time UwUMail is open. So it works offline and needs no keys.

import AppIntents
import Foundation

enum PrmStore {
    static let group = "group.app.uwumail"

    struct Person: Decodable, Hashable {
        let id: String
        let name: String
    }

    struct Snapshot: Decodable {
        let accountId: String
        let contacts: [Person]
        let top: [Person]
        let channels: [Person]
    }

    static var folder: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?
            .appendingPathComponent("prm", isDirectory: true)
    }

    /// What the page handed over last; nil with PRM off or before UwUMail was opened.
    static func snapshot() -> Snapshot? {
        guard let file = folder?.appendingPathComponent("snapshot.json"),
              let data = try? Data(contentsOf: file) else { return nil }
        return try? JSONDecoder().decode(Snapshot.self, from: data)
    }

    static func today() -> String {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.string(from: Date())
    }

    /// A check-in for today, waiting for the page. Throws when PRM isn't set up on this phone.
    static func checkIn(contactId: String, channelId: String?) throws {
        guard let snapshot = snapshot(), let folder else { throw PrmIntentError.notSetUp }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var item: [String: Any] = [
            "kind": "checkIn", "accountId": snapshot.accountId, "contactId": contactId, "date": today(),
        ]
        if let channelId { item["channelId"] = channelId }
        var line = try JSONSerialization.data(withJSONObject: item)
        line.append(0x0A)
        let file = folder.appendingPathComponent("queue.jsonl")
        if let handle = try? FileHandle(forWritingTo: file) {
            defer { try? handle.close() }
            try handle.seekToEnd()
            try handle.write(contentsOf: line)
        } else {
            try line.write(to: file, options: .atomic)
        }
        markDone(contactId)
    }

    /// Who was checked in today from this phone, for the widget's ticks.
    static func doneToday() -> Set<String> {
        guard let file = folder?.appendingPathComponent("widget-today.json"),
              let data = try? Data(contentsOf: file),
              let saved = try? JSONDecoder().decode([String: [String]].self, from: data) else { return [] }
        return Set(saved[today()] ?? [])
    }

    private static func markDone(_ contactId: String) {
        guard let file = folder?.appendingPathComponent("widget-today.json") else { return }
        var ids = doneToday()
        ids.insert(contactId)
        if let data = try? JSONEncoder().encode([today(): Array(ids)]) { try? data.write(to: file, options: .atomic) }
    }
}

enum PrmIntentError: Error, CustomLocalizedStringResourceConvertible {
    case notSetUp

    var localizedStringResource: LocalizedStringResource {
        "Open UwUMail and switch on Contacts with PRM first."
    }
}

struct ContactEntity: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Contact"
    static let defaultQuery = ContactQuery()

    let id: String
    let name: String

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }

    init(_ person: PrmStore.Person) {
        id = person.id
        name = person.name
    }
}

struct ContactQuery: EntityStringQuery {
    private var all: [PrmStore.Person] { PrmStore.snapshot()?.contacts ?? [] }

    func entities(for identifiers: [String]) async throws -> [ContactEntity] {
        all.filter { identifiers.contains($0.id) }.map(ContactEntity.init)
    }

    func entities(matching string: String) async throws -> [ContactEntity] {
        all.filter { $0.name.localizedStandardContains(string) }.map(ContactEntity.init)
    }

    /// The four people offered first (favorites, then recent contact), then everyone.
    func suggestedEntities() async throws -> [ContactEntity] {
        let snapshot = PrmStore.snapshot()
        let top = snapshot?.top ?? []
        let rest = (snapshot?.contacts ?? []).filter { !top.contains($0) }
        return (top + rest).map(ContactEntity.init)
    }
}

struct ChannelEntity: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Channel"
    static let defaultQuery = ChannelQuery()

    let id: String
    let name: String

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }
}

struct ChannelQuery: EntityQuery {
    private var all: [ChannelEntity] {
        (PrmStore.snapshot()?.channels ?? []).map { ChannelEntity(id: $0.id, name: $0.name) }
    }

    func entities(for identifiers: [String]) async throws -> [ChannelEntity] {
        all.filter { identifiers.contains($0.id) }
    }

    func suggestedEntities() async throws -> [ChannelEntity] { all }
}

/// "Kontakt mit … festhalten": for the Shortcuts automation "When I get a message from …".
struct RecordContactIntent: AppIntent {
    static let title: LocalizedStringResource = "Record contact with …"
    static let description = IntentDescription("Counts today as contact with this person, in UwUMail's Contacts.")
    static let openAppWhenRun = false

    @Parameter(title: "Contact")
    var contact: ContactEntity

    @Parameter(title: "Channel")
    var channel: ChannelEntity?

    static var parameterSummary: some ParameterSummary {
        Summary("Record contact with \(\.$contact) in \(\.$channel)")
    }

    func perform() async throws -> some IntentResult {
        try PrmStore.checkIn(contactId: contact.id, channelId: channel?.id)
        return .result()
    }
}

/// "Gerade gesprochen": Control Center, Action button, Shortcuts. iOS asks with whom.
struct JustTalkedIntent: AppIntent {
    static let title: LocalizedStringResource = "Just talked"
    static let description = IntentDescription("Records that you just talked with someone.")
    static let openAppWhenRun = false

    @Parameter(title: "Contact", requestValueDialog: "With whom?")
    var contact: ContactEntity

    func perform() async throws -> some IntentResult & ProvidesDialog {
        try PrmStore.checkIn(contactId: contact.id, channelId: nil)
        return .result(dialog: "Recorded: \(contact.name)")
    }
}

/// A person's button in the widget: the check-in without asking.
struct CheckInIntent: AppIntent {
    static let title: LocalizedStringResource = "Just talked with"
    static let isDiscoverable = false

    @Parameter(title: "Contact ID")
    var contactId: String

    init() {}

    init(contactId: String) {
        self.contactId = contactId
    }

    func perform() async throws -> some IntentResult {
        try PrmStore.checkIn(contactId: contactId, channelId: nil)
        return .result()
    }
}
