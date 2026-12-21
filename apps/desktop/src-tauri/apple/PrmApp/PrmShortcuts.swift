// The app's shortcuts (PRM's and Space's "In Space erfassen"), offered in the Shortcuts app and for the Action button without setup.
// App only: an extension must not declare them (apple/Prm/PrmIntents.swift has the intents).

import AppIntents

struct PrmShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: JustTalkedIntent(),
            phrases: ["Just talked in \(.applicationName)", "I just talked with \(\.$contact) in \(.applicationName)"],
            shortTitle: "Just talked",
            systemImageName: "person.wave.2"
        )
        AppShortcut(
            intent: RecordContactIntent(),
            phrases: ["Record contact in \(.applicationName)"],
            shortTitle: "Record contact",
            systemImageName: "checkmark.bubble"
        )
        AppShortcut(
            intent: CaptureInSpaceIntent(),
            phrases: ["Capture in Space with \(.applicationName)", "Capture in \(.applicationName)"],
            shortTitle: "Capture in Space",
            systemImageName: "square.and.pencil"
        )
    }
}
