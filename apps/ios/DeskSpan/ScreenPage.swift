// The computer's screen: the picture, the floating controls, and touch,
// Pencil, mouse and keyboard going back.

import SwiftUI
import WebRTC

struct ScreenPage: View {
    @EnvironmentObject private var session: Session
    /// nil while it is lost: the last picture stays.
    let video: RTCVideoTrack?
    @State private var bar = true
    /// Counts every wish to see the controls: each starts the three seconds again.
    @State private var asked = 0
    @State private var details = false

    private var live: Bool { session.phase == .live }
    private var passes: Bool { session.control && session.touch }

    var body: some View {
        ZStack(alignment: .top) {
            Color.black.ignoresSafeArea()
            Picture(track: video, session: session, passes: passes, showBar: show).ignoresSafeArea()
            if live {
                // While touches go to the computer, a tap can't bring the controls up.
                if passes, !bar { handle.transition(.opacity) }
                if bar { controls.padding(.top, 12).transition(.opacity) }
            }
        }
        .animation(.easeOut(duration: 0.25), value: bar)
        .task(id: "\(asked) \(live) \(details)") {
            guard live, !details, !UIAccessibility.isVoiceOverRunning else { return }
            try? await Task.sleep(for: .seconds(3))
            if !Task.isCancelled { bar = false }
        }
        .onChange(of: live) { if live { show() } else { details = false } }
        .statusBarHidden()
        .persistentSystemOverlays(.hidden)
        .defersSystemGestures(on: .all)
        .onAppear { UIApplication.shared.isIdleTimerDisabled = true }
        .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
        .accessibilityAction(named: "Show controls", show)
    }

    private func show() {
        bar = true
        asked += 1
    }

    private var handle: some View {
        Button(action: show) {
            Capsule().fill(.white.opacity(0.38)).frame(width: 36, height: 4).shadow(color: .black.opacity(0.5), radius: 2)
                .frame(width: 88, height: 26, alignment: .top).padding(.top, 5).contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Show the controls")
    }

    private var controls: some View {
        VStack(spacing: 10) {
            HStack(spacing: 2) {
                Button { details.toggle() } label: {
                    HStack(spacing: 8) {
                        Circle().fill(session.slow ? Calm.warn : Calm.good).frame(width: 10, height: 10)
                        if session.slow { Text("Slow").font(.footnote.weight(.semibold)).foregroundStyle(Calm.warn) }
                    }
                    .frame(minWidth: 48, minHeight: 48)
                    .contentShape(.rect)
                }
                .accessibilityLabel(session.slow ? "Slow connection" : "Connected")
                if session.hasSound {
                    tool(session.sound ? "speaker.wave.2" : "speaker.slash", session.sound ? "Turn sound off" : "Turn sound on", on: session.sound) { session.sound.toggle() }
                }
                if session.control {
                    tool(session.touch ? "hand.tap" : "hand.raised.slash", session.touch ? "Stop controlling the computer" : "Control the computer", on: session.touch) { session.touch.toggle() }
                }
                tool("xmark", "Disconnect", on: true) { session.leave() }.foregroundStyle(Calm.stop)
            }
            .padding(4)
            .background(Glass(shape: .capsule))
            if details {
                VStack(spacing: 4) {
                    Text("Connected to \(session.host)").font(.subheadline.weight(.semibold))
                    Text(session.slow ? (session.address?.isCable == true ? "Slow connection. Try another cable." : "Slow Wi-Fi. Move closer to the router, or use a USB cable.") : (session.address?.isCable == true ? "By USB. Working smoothly." : "Over Wi-Fi. Working smoothly."))
                        .font(.footnote).foregroundStyle(Calm.slate)
                }
                .multilineTextAlignment(.center)
                .padding(16)
                .frame(maxWidth: 300)
                .background(Glass(shape: .rect(cornerRadius: 20)))
            }
        }
        .foregroundStyle(Calm.text)
        .buttonStyle(.plain)
        .environment(\.colorScheme, .dark)
    }

    private func tool(_ icon: String, _ label: String, on: Bool, action: @escaping () -> Void) -> some View {
        Button {
            action()
            asked += 1
        } label: {
            Image(systemName: icon).font(.system(size: 18, weight: .medium)).frame(width: 48, height: 48).contentShape(.rect)
        }
        .opacity(on ? 1 : 0.6)
        .accessibilityLabel(label)
    }
}

private struct Glass<S: InsettableShape>: View {
    let shape: S
    var body: some View {
        shape.fill(.ultraThinMaterial).overlay(shape.fill(Calm.backdrop.opacity(0.6))).overlay(shape.strokeBorder(Calm.line))
    }
}

private struct Picture: UIViewRepresentable {
    let track: RTCVideoTrack?
    let session: Session
    let passes: Bool
    let showBar: () -> Void

    func makeUIView(context _: Context) -> InputView {
        let v = InputView()
        v.show(track)
        return v
    }

    func updateUIView(_ v: InputView, context _: Context) {
        v.send = { [weak session] in session?.input($0) }
        v.showBar = showBar
        v.passes = passes
        v.show(track)
    }

    static func dismantleUIView(_ v: InputView, coordinator _: ()) { v.show(nil) }
}

/// Draws the picture and turns touches into the "input" messages
/// (packages/protocol/ts, `InputEvent`).
final class InputView: UIView, RTCVideoViewDelegate {
    var send: ([String: Any]) -> Void = { _ in }
    var showBar: () -> Void = {}
    /// Touches go to the computer; otherwise a tap shows the controls.
    var passes = false

    private let picture = RTCMTLVideoView()
    private var track: RTCVideoTrack?
    private var size = CGSize.zero
    private var ids: [UITouch: Int] = [:]
    private var nextId = 1
    private var keys = Set<String>()

    override init(frame: CGRect) {
        super.init(frame: frame)
        isMultipleTouchEnabled = true
        picture.videoContentMode = .scaleAspectFit
        picture.isUserInteractionEnabled = false
        picture.delegate = self
        addSubview(picture)
        addGestureRecognizer(UIHoverGestureRecognizer(target: self, action: #selector(hover)))
        // A mouse wheel or trackpad; fingers draw and click instead.
        let scroll = UIPanGestureRecognizer(target: self, action: #selector(scrolled))
        scroll.allowedScrollTypesMask = .all
        scroll.allowedTouchTypes = []
        addGestureRecognizer(scroll)
        isAccessibilityElement = true
        accessibilityLabel = "The computer's screen"
        accessibilityTraits = [.image, .allowsDirectInteraction]
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("not used") }

    func show(_ new: RTCVideoTrack?) {
        guard new !== track else { return }
        track?.remove(picture)
        track = new
        new?.add(picture)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        picture.frame = bounds
    }

    nonisolated func videoView(_: RTCVideoRenderer, didChangeVideoSize size: CGSize) {
        Task { @MainActor in self.size = size }
    }

    /// 0...1 of the picture; nil on the black bars.
    static func spot(_ p: CGPoint, in bounds: CGRect, picture: CGSize) -> (point: CGPoint, inside: Bool) {
        guard picture.width > 0, picture.height > 0, bounds.width > 0, bounds.height > 0 else { return (.zero, false) }
        let scale = min(bounds.width / picture.width, bounds.height / picture.height)
        let w = picture.width * scale, h = picture.height * scale
        let x = (p.x - bounds.midX + w / 2) / w, y = (p.y - bounds.midY + h / 2) / h
        return (CGPoint(x: min(max(x, 0), 1), y: min(max(y, 0), 1)), (0 ... 1).contains(x) && (0 ... 1).contains(y))
    }

    // MARK: touch, Pencil, mouse

    private func pointer(_ t: UITouch, _ kind: String, _ id: Int, _ event: UIEvent?) {
        let (p, inside) = Self.spot(t.preciseLocation(in: self), in: bounds, picture: size)
        if kind == "d", !inside { return }
        var m: [String: Any] = ["k": "p", "e": kind, "id": id, "x": p.x, "y": p.y, "tx": 0, "ty": 0]
        switch t.type {
        case .pencil:
            // Altitude and azimuth → how far it leans left/right and up/down.
            let lean = tan(.pi / 2 - max(t.altitudeAngle, 0.05)), a = t.azimuthAngle(in: self)
            m["pt"] = "p"
            m["pr"] = t.maximumPossibleForce > 0 ? t.force / t.maximumPossibleForce : 0.5
            m["tx"] = Int(atan(cos(a) * lean) * 180 / .pi)
            m["ty"] = Int(atan(sin(a) * lean) * 180 / .pi)
            m["b"] = kind == "u" ? 0 : 1
        case .indirectPointer:
            m["pt"] = "m"
            m["pr"] = 0.5
            // Button 1 left, 2 right: the same bits as a browser's.
            m["b"] = kind == "u" ? 0 : max(event?.buttonMask.rawValue ?? 1, 1)
        default:
            m["pt"] = "t"
            m["pr"] = 0.5
            m["b"] = kind == "u" ? 0 : 1
        }
        send(m)
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        becomeFirstResponder()
        guard passes else {
            showBar()
            return
        }
        for t in touches {
            ids[t] = nextId
            pointer(t, "d", nextId, event)
            nextId += 1
        }
        // Three fingers: the controls, and no half-finished click.
        if ids.count >= 3 {
            for (t, id) in ids { pointer(t, "c", id, event) }
            showBar()
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        for t in touches {
            guard let id = ids[t] else { continue }
            // Every point the Pencil drew, not just the last one.
            for c in event?.coalescedTouches(for: t) ?? [t] { pointer(c, "m", id, event) }
        }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        for t in touches { if let id = ids.removeValue(forKey: t) { pointer(t, "u", id, event) } }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        for t in touches { if let id = ids.removeValue(forKey: t) { pointer(t, "c", id, event) } }
    }

    @objc private func hover(_ g: UIHoverGestureRecognizer) {
        guard g.state == .began || g.state == .changed else { return }
        let p = g.location(in: self)
        if p.y < 10 || !passes { showBar() }
        let (spot, _) = Self.spot(p, in: bounds, picture: size)
        send(["k": "p", "e": "m", "id": 0, "pt": "m", "x": spot.x, "y": spot.y, "pr": 0, "tx": 0, "ty": 0, "b": 0])
    }

    @objc private func scrolled(_ g: UIPanGestureRecognizer) {
        let d = g.translation(in: self), (spot, _) = Self.spot(g.location(in: self), in: bounds, picture: size)
        g.setTranslation(.zero, in: self)
        // A browser's wheel counts the other way.
        send(["k": "w", "x": spot.x, "y": spot.y, "dx": -d.x, "dy": -d.y])
    }

    // MARK: a connected keyboard

    override var canBecomeFirstResponder: Bool { true }
    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil { becomeFirstResponder() } else { releaseKeys() }
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if !key(presses, "d") { super.pressesBegan(presses, with: event) }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if !key(presses, "u") { super.pressesEnded(presses, with: event) }
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        releaseKeys()
        super.pressesCancelled(presses, with: event)
    }

    private func key(_ presses: Set<UIPress>, _ kind: String) -> Bool {
        var handled = false
        for case let code? in presses.map({ $0.key.flatMap { KeyCodes.code(Int($0.keyCode.rawValue)) } }) {
            if kind == "d" { keys.insert(code) } else { keys.remove(code) }
            send(["k": "k", "e": kind, "code": code, "mac": true])
            handled = true
        }
        return handled
    }

    private func releaseKeys() {
        for code in keys { send(["k": "k", "e": "u", "code": code, "mac": true]) }
        keys = []
    }
}

/// USB keyboard numbers → the names browsers use (`KeyboardEvent.code`).
enum KeyCodes {
    private static let others: [Int: String] = [
        40: "Enter", 41: "Escape", 42: "Backspace", 43: "Tab", 44: "Space", 45: "Minus", 46: "Equal", 47: "BracketLeft", 48: "BracketRight",
        49: "Backslash", 51: "Semicolon", 52: "Quote", 53: "Backquote", 54: "Comma", 55: "Period", 56: "Slash", 57: "CapsLock",
        73: "Insert", 74: "Home", 75: "PageUp", 76: "Delete", 77: "End", 78: "PageDown", 79: "ArrowRight", 80: "ArrowLeft", 81: "ArrowDown", 82: "ArrowUp",
        100: "IntlBackslash", 224: "ControlLeft", 225: "ShiftLeft", 226: "AltLeft", 227: "MetaLeft", 228: "ControlRight", 229: "ShiftRight", 230: "AltRight", 231: "MetaRight",
    ]

    static func code(_ usage: Int) -> String? {
        switch usage {
        case 4 ... 29: "Key\(Character(UnicodeScalar(UInt8(usage - 4 + 65))))"
        case 30 ... 38: "Digit\(usage - 29)"
        case 39: "Digit0"
        case 58 ... 69: "F\(usage - 57)"
        default: others[usage]
        }
    }
}
