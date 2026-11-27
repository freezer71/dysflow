import AppKit
import KeyboardShortcuts
import SwiftUI
import XCTest
@testable import Dysflow

/// Le banc de captures « Felt », côté Mac : chaque scène de
/// `scripts/captures-felt.sh` en PNG, rendue hors écran, pour la comparer à
/// la même scène de l'app GPUI (`app/tests/captures.rs`).
///
/// Sauté sans `DYSFLOW_CAPTURES_DIR` (le dossier de sortie) : le script la
/// passe par `TEST_RUNNER_DYSFLOW_CAPTURES_DIR`, que xcodebuild remet à
/// l'hôte des tests sans son préfixe.
///
/// Rien ne s'affiche : les vues vivent dans une fenêtre jamais mise à
/// l'écran (ni `orderFront`, ni fenêtre clé, ni activation), et l'image vient
/// de `cacheDisplay(in:to:)`, en sRGB, à 2 pixels par point quel que soit
/// l'écran. L'apparence (clair, sombre, contraste) se pose sur la fenêtre et
/// la vue, jamais sur le système. Le lecteur est muet ; les modèles, les
/// réglages et les raccourcis montrés sont des doublures.
@MainActor
final class FeltCapturesTests: XCTestCase {
    static let outputVariable = "DYSFLOW_CAPTURES_DIR"
    /// La taille du lecteur à l'ouverture (`ReaderPlacement.defaultFrame`) sur
    /// un écran d'au moins 1267 × 934 pt : 760 × 560, son maximum. Fixe ici,
    /// pour que les deux apps se comparent quel que soit l'écran de ce Mac.
    static let readerSize = CGSize(width: PanelGeometry.maximumWidth, height: 560)
    /// La fenêtre des réglages à l'ouverture (`DysflowApp`, `.defaultSize`).
    static let settingsSize = CGSize(width: ReglagesView.idealWidth, height: ReglagesView.idealHeight)
    /// Le mot où la lecture est en pause dans `lecture-en-cours` : le 12e
    /// (indice global 11), comme côté GPUI.
    static let pausedWord: UInt32 = 11

    private var output: URL!
    private var controllers: [PanelController] = []
    private var savedArguments: [String: Any]?

    override func setUp() async throws {
        try await super.setUp()
        guard let dir = ProcessInfo.processInfo.environment[Self.outputVariable], !dir.isEmpty else {
            throw XCTSkip("\(Self.outputVariable) absent : le banc de captures ne tourne que par scripts/captures-felt.sh")
        }
        output = URL(fileURLWithPath: dir, isDirectory: true)
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        maskUserDefaults()
    }

    override func tearDown() async throws {
        controllers.forEach { $0.close() }
        controllers = []
        if let savedArguments {
            UserDefaults.standard.setVolatileDomain(savedArguments, forName: UserDefaults.argumentDomain)
        }
        try await super.tearDown()
    }

    // MARK: - Scènes

    func testReaderScenes() throws {
        let text = try Self.demoText()
        for variant in Variant.allCases {
            let rest = try readerController(text: text)
            try capture(ReaderCapture(controller: rest, theme: variant.theme), size: Self.readerSize,
                        appearance: variant.appearance, name: "lecture-repos-\(variant.rawValue)")

            let paused = try readerController(text: text)
            try pause(paused, atWord: Self.pausedWord)
            try capture(ReaderCapture(controller: paused, theme: variant.theme), size: Self.readerSize,
                        appearance: variant.appearance, name: "lecture-en-cours-\(variant.rawValue)")

            let empty = try readerController(text: nil)
            try capture(ReaderCapture(controller: empty, theme: variant.theme), size: Self.readerSize,
                        appearance: variant.appearance, name: "vide-\(variant.rawValue)")
        }
    }

    func testSettingsScenes() throws {
        let suite = "dysflow.tests.captures.reglages"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        for variant in Variant.allCases {
            for section in SettingsSection.allCases {
                defaults.removePersistentDomain(forName: suite)
                let navigation = SettingsNavigation(defaults: defaults)
                guard navigation.available.contains(section) else {
                    // La Dictée n'existe que sous macOS 26.
                    continue
                }
                navigation.select(section)
                let model = ReaderModel(reader: CaptureReader.make())
                try capture(ReglagesView(model: model, navigation: navigation), size: Self.settingsSize,
                            appearance: variant.appearance, name: "reglages-\(section.rawValue)-\(variant.rawValue)",
                            settle: 1.5)
            }
        }
    }

    /// La feuille « Bibliothèque des modèles » (Dictée), à sa taille, sur les
    /// modèles de la doublure ; la dictée de macOS choisie. La bibliothèque
    /// des voix n'a pas de scène : elle liste les voix installées sur ce Mac
    /// (`VoiceSection.installedMacVoices`), qui changent d'un Mac à l'autre.
    func testLibrarySheetScenes() throws {
        let size = CGSize(width: ModelLibrarySheet.width, height: ModelLibrarySheet.height)
        for variant in Variant.allCases {
            let reader = CaptureReader.make()
            let model = ReaderModel(reader: reader)
            let rows = DictationSection.rows(reader.voices(), chosen: DictationModel.system)
            let sheet = ModelLibrarySheet(model: model, rows: rows, locked: false,
                                          onUse: { _ in }, removed: { _ in }, onChange: {})
            try capture(sheet, size: size, appearance: variant.appearance,
                        name: "reglages-bibliotheque-modeles-\(variant.rawValue)", settle: 1.0)
        }
    }

    // MARK: - Mise en scène

    enum Variant: String, CaseIterable {
        case clair, sombre, contraste

        /// L'apparence d'AppKit : elle décide des couleurs adaptatives
        /// (`NSColor.adaptive`, `Palette`) et des contrôles du système.
        var appearance: NSAppearance {
            switch self {
            case .clair: NSAppearance(named: .aqua)!
            case .sombre: NSAppearance(named: .darkAqua)!
            case .contraste: NSAppearance(named: .accessibilityHighContrastAqua)!
            }
        }

        /// Les couleurs du lecteur, celles que `PanelContent` choisirait
        /// (`Theme.resolve`), sans lire « Augmenter le contraste » du système.
        var theme: Theme {
            switch self {
            case .clair: .paper
            case .sombre: .night
            case .contraste: .contrast
            }
        }
    }

    /// Le texte de démonstration partagé avec le banc GPUI.
    static func demoText(file: String = #filePath) throws -> String {
        let root = URL(fileURLWithPath: file)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        return try String(contentsOf: root.appendingPathComponent("tests/fixtures/felt-captures.md"), encoding: .utf8)
    }

    /// Un lecteur à l'état de son ouverture, jamais montré (pas de `show()`) :
    /// la vue capturée reprend ce que `PanelContent` pose en mode lecteur.
    private func readerController(text: String?) throws -> PanelController {
        let model = ReaderModel(reader: CaptureReader.make())
        if let text {
            model.open(text: text, source: "captures")
            XCTAssertTrue(waitUntil { model.refresh(); return model.snapshot.revision >= 1 && model.snapshot.hasDocument },
                          "le texte de démonstration ne s'ouvre pas")
        } else {
            // Sans texte, le lecteur ne publie rien tant qu'on ne lui demande
            // rien : la barre montrerait « 0× » et un volume coupé. Une pause
            // (ignorée sans texte) le fait publier.
            model.send(.pause)
        }
        if !waitUntil(3, { model.refresh(); return model.snapshot.speed > 0 }) {
            print("captures : le lecteur muet n'a publié ni vitesse ni volume")
        }
        let name = "dysflow.tests.captures.panneau"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
        let controller = PanelController(model: model, store: DisplayModeStore(defaults: defaults))
        controller.pasteboard = NSPasteboard(name: NSPasteboard.Name("fr.dysflow.tests.captures"))
        controllers.append(controller)
        // Les réglages de lecture du lecteur muet (ceux par défaut).
        controller.reloadReading()
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        return controller
    }

    /// Pause au mot d'indice global `index` : le saut absolu du lecteur.
    private func pause(_ controller: PanelController, atWord index: UInt32) throws {
        let model = controller.model
        let sentence = try XCTUnwrap(model.document.blocks.flatMap(\.sentences)
            .first { $0.words.contains { $0.index == index } }, "le texte a moins de \(index + 1) mots")
        let word = try XCTUnwrap(sentence.words.firstIndex { $0.index == index })
        model.send(.seekToWord(sentence: sentence.id, word: UInt32(word)))
        XCTAssertTrue(waitUntil { model.refresh(); return model.word == index && !model.snapshot.playing },
                      "pause au mot \(index) : lu \(String(describing: model.word))")
    }

    /// Les réglages de l'utilisateur ne sont jamais lus : l'hôte a le même
    /// identifiant que l'app installée, donc les mêmes préférences. Le
    /// domaine des arguments, volatile et prioritaire, pose les valeurs par
    /// défaut de ce que montrent les réglages (raccourcis, dictée) ; il est
    /// rétabli au tearDown.
    private func maskUserDefaults() {
        let standard = UserDefaults.standard
        let arguments = standard.volatileDomain(forName: UserDefaults.argumentDomain)
        savedArguments = arguments
        var masked = arguments
        for name in [KeyboardShortcuts.Name.readSelection, .showPanel, .dictate] {
            if let shortcut = name.defaultShortcut,
               let json = try? JSONEncoder().encode(shortcut), let encoded = String(data: json, encoding: .utf8) {
                masked["KeyboardShortcuts_\(name.rawValue)"] = encoded
            }
        }
        masked[DictationModifier.defaultsKey] = DictationModifier.rightOption.rawValue
        masked[DictationLanguage.defaultsKey] = DictationLanguage.french.rawValue
        masked[DictationModel.defaultsKey] = DictationModel.system
        masked[DictationStats.defaultsKey] = true
        masked[MicrophoneChoice.defaultsKey] = MicrophoneChoice.builtInOverBluetooth.rawValue
        standard.setVolatileDomain(masked, forName: UserDefaults.argumentDomain)
    }

    // MARK: - Rendu hors écran

    /// Rend `view` à `size` points, à 2 pixels par point, en sRGB, et
    /// l'écrit sous `<name>.png`. La fenêtre n'est jamais mise à l'écran.
    private func capture<V: View>(_ view: V, size: CGSize, appearance: NSAppearance, name: String,
                                  settle: TimeInterval = 0.6) throws {
        let host = NSHostingView(rootView: view.frame(width: size.width, height: size.height))
        host.appearance = appearance
        host.frame = CGRect(origin: .zero, size: size)
        let window = NSWindow(contentRect: CGRect(origin: .zero, size: size), styleMask: [.borderless],
                              backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        window.appearance = appearance
        window.isOpaque = false
        window.backgroundColor = .clear
        window.contentView = host
        defer {
            window.contentView = nil
            window.close()
        }
        // Les tâches de la vue (réglages lus, modèles listés) et la mise en
        // page du texte, jusqu'à l'état final : rien n'anime une pause.
        let deadline = Date().addingTimeInterval(settle)
        while Date() < deadline {
            host.layoutSubtreeIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        }
        host.layoutSubtreeIfNeeded()
        XCTAssertFalse(window.isVisible, "la fenêtre de capture n'est jamais à l'écran")

        let rep = try XCTUnwrap(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: Int(size.width * 2), pixelsHigh: Int(size.height * 2),
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .calibratedRGB, bytesPerRow: 0, bitsPerPixel: 0)?.retagging(with: .sRGB))
        rep.size = size
        host.cacheDisplay(in: host.bounds, to: rep)
        let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
        try png.write(to: output.appendingPathComponent("\(name).png"))
    }
}

/// Le contenu du lecteur tel que `PanelContent` le pose en mode lecteur (le
/// cadre arrondi, ses marges, `ReaderView`), avec un thème donné : le vrai
/// `PanelContent` lit la forme du contrôleur, qui n'est « lecteur » qu'une
/// fois la fenêtre montrée, et le contraste du système.
private struct ReaderCapture: View {
    let controller: PanelController
    let theme: Theme

    var body: some View {
        let reading = controller.reading
        let style = ReadingStyle(font: reading.font, size: reading.size, lineSpacing: reading.lineSpacing,
                                 ruler: reading.readingRuler, theme: theme)
        ReaderView(controller: controller, style: style)
            .padding(.horizontal, PanelGeometry.horizontalPadding)
            .padding(.top, 18)
            .padding(.bottom, 10)
            .environment(\.panelTheme, theme)
            .background(
                RoundedRectangle(cornerRadius: 20)
                    .fill(Color(nsColor: theme.background))
                    .overlay(RoundedRectangle(cornerRadius: 20)
                        .strokeBorder(Color(nsColor: theme.border), lineWidth: 1))
            )
            .ignoresSafeArea()
    }
}

/// Le lecteur muet, dont la table des modèles est une doublure : la vraie
/// lirait les modèles installés sur ce Mac (Application Support).
final class CaptureReader: DysflowReader, @unchecked Sendable {
    static func make() -> CaptureReader {
        // Une référence de plus sur le même lecteur Rust (Arc cloné).
        CaptureReader(unsafeFromHandle: DysflowReader.silent().uniffiCloneHandle())
    }

    override func voices() -> [VoiceModel] {
        var kokoro = VoiceModel.sample(id: "kokoro_82m_mlx", name: "Kokoro", bytes: 342_264_783,
                                       installed: true, active: true)
        kokoro.diskBytes = 342_264_783
        var parakeet = VoiceModel.sample(id: "parakeet_tdt_v3", name: "Parakeet v3", bytes: 640_000_000,
                                         kind: "dictation", installed: true)
        parakeet.diskBytes = 640_000_000
        return [kokoro,
         VoiceModel.sample(id: "qwen3_tts_mlx", name: "Qwen3-TTS", bytes: 1_200_000_000, installed: false),
         parakeet,
         VoiceModel.sample(id: "whisper_tiny_4bit", name: "Whisper tiny", bytes: 40_000_000, kind: "dictation",
                           installed: false)]
    }

    override func modelsDiskUsage() -> UInt64 { 982_264_783 }
    override func freeSpace() -> UInt64? { 120_000_000_000 }
}
