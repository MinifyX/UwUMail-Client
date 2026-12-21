// Space (plan space, phase 4): a widget for the Home and Lock Screen whose tap opens the capture
// field, with today's open tasks where there is room; the store is apple/Prm/SpaceStore.swift.
//
// "Gerade gesprochen" (plan prm-channels §7): a Home Screen widget with the four people offered
// first, a tap checks one in for today; and from iOS 18 a control for Control Center and the
// Action button, where iOS asks with whom. The intents and the store are in apple/Prm.

import AppIntents
import SwiftUI
import WidgetKit

@main
struct UwUMailWidgets: WidgetBundle {
    var body: some Widget {
        JustTalkedWidget()
        SpaceWidget()
        if #available(iOSApplicationExtension 18.0, *) {
            JustTalkedControl()
        }
    }
}

struct JustTalkedEntry: TimelineEntry {
    let date: Date
    let people: [PrmStore.Person]
    let done: Set<String>
    let setUp: Bool
}

struct JustTalkedProvider: TimelineProvider {
    func placeholder(in context: Context) -> JustTalkedEntry {
        JustTalkedEntry(date: Date(), people: [], done: [], setUp: true)
    }

    func getSnapshot(in context: Context, completion: @escaping (JustTalkedEntry) -> Void) {
        completion(entry())
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<JustTalkedEntry>) -> Void) {
        // The page changes the four only while UwUMail is open; the ticks reset at midnight.
        let next = Calendar.current.nextDate(
            after: Date(), matching: DateComponents(hour: 0, minute: 1), matchingPolicy: .nextTime
        ) ?? Date().addingTimeInterval(3600)
        completion(Timeline(entries: [entry()], policy: .after(min(next, Date().addingTimeInterval(1800)))))
    }

    private func entry() -> JustTalkedEntry {
        let snapshot = PrmStore.snapshot()
        return JustTalkedEntry(
            date: Date(), people: Array((snapshot?.top ?? []).prefix(4)), done: PrmStore.doneToday(),
            setUp: snapshot != nil
        )
    }
}

struct JustTalkedView: View {
    let entry: JustTalkedEntry
    @Environment(\.widgetFamily) private var family

    private let pink = Color(red: 1, green: 0.30, blue: 0.55)

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Just talked").font(.headline)
            if !entry.setUp || entry.people.isEmpty {
                Text("Open UwUMail to set this up.").font(.caption).foregroundStyle(.secondary)
                Spacer(minLength: 0)
            } else {
                let columns = Array(repeating: GridItem(.flexible(), spacing: 8), count: family == .systemSmall ? 2 : 4)
                LazyVGrid(columns: columns, spacing: 8) {
                    ForEach(entry.people, id: \.id) { person in
                        Button(intent: CheckInIntent(contactId: person.id)) {
                            VStack(spacing: 4) {
                                ZStack {
                                    Circle().fill(pink.opacity(0.18))
                                    if entry.done.contains(person.id) {
                                        Image(systemName: "checkmark").font(.headline).foregroundStyle(pink)
                                    } else {
                                        Text(initials(person.name)).font(.subheadline.bold()).foregroundStyle(pink)
                                    }
                                }
                                .frame(width: 40, height: 40)
                                Text(person.name).font(.caption2).lineLimit(1)
                            }
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(Text(person.name))
                    }
                }
                if family != .systemSmall {
                    Text("Tap who you just talked to.").font(.caption2).foregroundStyle(.secondary)
                }
            }
        }
        .containerBackground(.background, for: .widget)
    }

    private func initials(_ name: String) -> String {
        name.split(separator: " ").prefix(2).compactMap(\.first).map(String.init).joined().uppercased()
    }
}

struct JustTalkedWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "app.uwumail.justTalked", provider: JustTalkedProvider()) { entry in
            JustTalkedView(entry: entry)
        }
        .configurationDisplayName("Just talked")
        .description("Tap who you just talked to.")
        .supportedFamilies([.systemSmall, .systemMedium])
    }
}

@available(iOSApplicationExtension 18.0, *)
struct JustTalkedControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "app.uwumail.justTalked.control") {
            ControlWidgetButton(action: JustTalkedIntent()) {
                Label("Just talked", systemImage: "person.wave.2")
            }
        }
        .displayName("Just talked")
    }
}

struct SpaceEntry: TimelineEntry {
    let date: Date
    /// Nil before UwUMail handed any over (no Space, or not opened yet).
    let today: [String]?
}

struct SpaceProvider: TimelineProvider {
    func placeholder(in context: Context) -> SpaceEntry {
        SpaceEntry(date: Date(), today: [])
    }

    func getSnapshot(in context: Context, completion: @escaping (SpaceEntry) -> Void) {
        completion(SpaceEntry(date: Date(), today: SpaceStore.today()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<SpaceEntry>) -> Void) {
        // The app reloads it when the tasks change; this only clears yesterday's after midnight.
        let next = Calendar.current.nextDate(
            after: Date(), matching: DateComponents(hour: 0, minute: 1), matchingPolicy: .nextTime
        ) ?? Date().addingTimeInterval(3600)
        completion(Timeline(entries: [SpaceEntry(date: Date(), today: SpaceStore.today())], policy: .after(next)))
    }
}

struct SpaceView: View {
    let entry: SpaceEntry
    @Environment(\.widgetFamily) private var family

    private let pink = Color(red: 1, green: 0.30, blue: 0.55)

    var body: some View {
        content
            .widgetURL(URL(string: "app.uwumail://space/capture"))
            .containerBackground(.background, for: .widget)
    }

    @ViewBuilder private var content: some View {
        switch family {
        case .accessoryCircular:
            ZStack {
                AccessoryWidgetBackground()
                Image(systemName: "square.and.pencil").font(.title3)
            }
            .accessibilityLabel(Text("Capture in Space"))
        case .accessoryRectangular:
            VStack(alignment: .leading, spacing: 2) {
                Label("Capture in Space", systemImage: "square.and.pencil").font(.headline)
                if let first = entry.today?.first {
                    // Hidden while the phone is locked.
                    Text(first).font(.caption).lineLimit(1).privacySensitive()
                } else {
                    Text("Tap to capture.").font(.caption).foregroundStyle(.secondary)
                }
            }
        default:
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("Today").font(.headline)
                    Spacer()
                    Image(systemName: "square.and.pencil")
                        .font(.headline)
                        .foregroundStyle(pink)
                        .accessibilityLabel(Text("Capture in Space"))
                }
                let tasks = entry.today ?? []
                if tasks.isEmpty {
                    Text(entry.today == nil ? "Tap to capture." : "Nothing left for today.")
                        .font(.caption).foregroundStyle(.secondary)
                } else {
                    ForEach(Array(tasks.prefix(family == .systemSmall ? 3 : 4).enumerated()), id: \.offset) { _, task in
                        Label(task, systemImage: "circle").font(.caption).lineLimit(1).privacySensitive()
                    }
                }
                Spacer(minLength: 0)
            }
        }
    }
}

struct SpaceWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "app.uwumail.space", provider: SpaceProvider()) { entry in
            SpaceView(entry: entry)
        }
        .configurationDisplayName("Space: capture")
        .description("A field for a quick note, and what's left for today.")
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryCircular, .accessoryRectangular])
    }
}
