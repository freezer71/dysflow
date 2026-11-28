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
    /// La recherche de la scène `recherche` : trois phrases du texte la
    /// contiennent (le titre, « pause », « espace ») ; le rang dit « 1 / 3 ».
    static let searchQuery = "pa"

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

    /// Les surfaces du lecteur, sur le texte de démonstration : le sommaire
    /// ouvert, la recherche validée (« 1 / 3 »), l'aide des raccourcis, et
    /// l'éditeur. L'éditeur ne s'ouvre que dans le lecteur
    /// (`beginEditing`) : le contrôleur passe en mode lecteur, sa fenêtre
    /// reste invisible (l'hôte des tests, `Headless`), et la vue capturée
    /// est toujours celle de `ReaderCapture`.
    func testReaderSurfaceScenes() throws {
        let text = try Self.demoText()
        for variant in Variant.allCases {
            let contents = try readerController(text: text)
            contents.sidebarVisible = true
            try capture(ReaderCapture(controller: contents, theme: variant.theme), size: Self.readerSize,
                        appearance: variant.appearance, name: "sommaire-\(variant.rawValue)")

            let search = try readerController(text: text)
            search.searchActive = true
            search.model.send(.search(query: Self.searchQuery))
            XCTAssertTrue(waitUntil { search.model.refresh(); return search.model.snapshot.search?.count == 3 },
                          "« \(Self.searchQuery) » : \(String(describing: search.model.snapshot.search))")
            try capture(ReaderCapture(controller: search, theme: variant.theme),
                        size: Self.readerSize, appearance: variant.appearance,
                        name: "recherche-\(variant.rawValue)")

            let help = try readerController(text: text)
            help.helpVisible = true
            try capture(ReaderCapture(controller: help, theme: variant.theme), size: Self.readerSize,
                        appearance: variant.appearance, name: "aide-\(variant.rawValue)")

            let editor = try readerController(text: text)
            editor.apply(.choose(.reader))
            editor.beginEditing()
            XCTAssertTrue(editor.editing, "l'éditeur ne s'ouvre pas")
            try capture(ReaderCapture(controller: editor, theme: variant.theme), size: Self.readerSize,
                        appearance: variant.appearance, name: "edition-\(variant.rawValue)")
        }
    }

    /// La feuille « Bibliothèque des voix », à sa taille, sur les voix de la
    /// doublure (`CaptureReader.voiceLibrary`) ; les voix de macOS
    /// installées sur ce Mac (genre, qualité) remplacées par aucune.
    func testVoiceLibrarySheetScenes() throws {
        let size = CGSize(width: VoiceLibrarySheet.width, height: VoiceLibrarySheet.height)
        for variant in Variant.allCases {
            let model = ReaderModel(reader: CaptureReader.make())
            let sheet = VoiceLibrarySheet(model: model, sampleText: previewSampleText(language: "fr"), speed: 1,
                                          macVoices: { [] }, onUse: { _ in })
            try capture(sheet, size: size, appearance: variant.appearance,
                        name: "reglages-bibliotheque-voix-\(variant.rawValue)", settle: 1.0)
        }
    }

    /// La feuille « Bibliothèque des modèles » (Dictée), à sa taille, sur les
    /// modèles de la doublure ; la dictée de macOS choisie.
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

    /// La pilule de la dictée seule, à la taille de sa fenêtre (328 × 104) :
    /// la carte que `DictationWindow` peint (fond et filet du thème, rayon
    /// 16), ouverte, et `DictationView` par-dessus. Le moteur est une
    /// doublure qui dit ce que la scène montre ; aucun micro ne s'ouvre.
    /// `dictee-copier` n'existe pas ici : le Mac colle toujours.
    func testDictationScenes() throws {
        let size = CGSize(width: DictationMetrics.windowWidth, height: DictationMetrics.windowHeight)
        let listening: [DictationEvent] = [
            .loaded(.milliseconds(1400)), .listening,
            .text(Self.dictated.settled, isFinal: true), .text(Self.dictated.pending, isFinal: false),
            .latency(.milliseconds(120)), .memory(506_000_000),
        ]
        for variant in Variant.allCases {
            for (name, events) in [("dictee-ecoute", listening), ("dictee-installation", [.downloading(0.42)])] {
                let controller = DictationController(engine: CaptureDictationEngine(events: events),
                                                     insert: { _ in .nothing }, language: { .french },
                                                     target: { nil })
                controller.running = { (RoutingDictationEngine.Running(name: "Parakeet v3", fallback: false), nil) }
                controller.toggle()
                XCTAssertTrue(waitUntil { controller.phase == (name == "dictee-ecoute" ? .listening
                                                                : .preparing(download: 0.42)) },
                              "\(name) : \(controller.phase)")
                try capture(DictationCapture(controller: controller, dark: variant == .sombre), size: size,
                            appearance: variant.appearance, name: "\(name)-\(variant.rawValue)", settle: 1.0)
                controller.cancel()
            }
        }
    }

    /// Le texte dicté des scènes de la pilule (le même côté GPUI).
    static let dictated = (settled: "Les monades permettent d'enchaîner des calculs",
                           pending: "qui portent un contexte")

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
            .overlay { if controller.helpVisible { HelpOverlay(theme: theme) } }
            .ignoresSafeArea()
    }
}

/// La pilule telle que `DictationWindow` la montre une fois ouverte : la
/// carte (le calque `card`, aux couleurs de `paint()`) au centre de la
/// fenêtre, `DictationView` par-dessus.
private struct DictationCapture: View {
    let controller: DictationController
    let dark: Bool

    var body: some View {
        let theme = Theme.resolve(dark: dark,
                                  increaseContrast: NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast)
        ZStack {
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Color(nsColor: theme.background))
                .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(Color(nsColor: theme.border), lineWidth: 1))
                .frame(width: DictationMetrics.width, height: DictationMetrics.height)
            DictationView(controller: controller)
        }
        .frame(width: DictationMetrics.windowWidth, height: DictationMetrics.windowHeight)
    }
}

/// Le moteur de la dictée des captures : il dit ses événements et rend la
/// main, sans micro ni modèle.
@MainActor
final class CaptureDictationEngine: DictationEngine {
    let events: [DictationEvent]

    init(events: [DictationEvent]) { self.events = events }

    func start(locale: Locale, events: @escaping @MainActor @Sendable (DictationEvent) -> Void) async throws {
        self.events.forEach(events)
    }

    func finish() async {}
    func cancel() async {}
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

    /// Les voix de la bibliothèque, celles du banc GPUI (`library()` dans
    /// `app/tests/captures.rs`) : ni les modèles, ni les voix de ce Mac.
    override func voiceLibrary(systemLocale: String) -> [LibraryVoice] {
        func voice(_ model: String, _ label: String, _ id: String, _ accent: String, _ gender: String,
                   recommended: Bool = false, active: Bool = false) -> LibraryVoice {
            LibraryVoice(modelId: model == "macOS" ? "system" : "kokoro_82m_mlx", modelLabel: model,
                         voiceId: id, label: label, language: "fr", accent: accent, gender: gender, locale: "",
                         recommended: recommended, modelActive: model == "Kokoro", active: active)
        }
        return [voice("Kokoro", "ff_siwis", "ff_siwis", "française", "femme", recommended: true, active: true),
                voice("Kokoro", "af_heart", "af_heart", "américaine", "femme"),
                voice("Kokoro", "am_fenrir", "am_fenrir", "américaine", "homme"),
                voice("Kokoro", "bf_emma", "bf_emma", "britannique", "femme"),
                voice("macOS", "Voix par défaut de macOS", "", "française", ""),
                voice("macOS", "Thomas", "Thomas", "française", "")]
    }

    override func modelsDiskUsage() -> UInt64 { 982_264_783 }
    override func freeSpace() -> UInt64? { 120_000_000_000 }
}
