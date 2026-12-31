// One connection to a computer: pairing and signalling over a WebSocket, then
// the picture, sound and input over WebRTC (decoded by VideoToolbox).

import AVFAudio
import SwiftUI
import WebRTC

@MainActor
final class Session: NSObject, ObservableObject {
    enum Phase: Equatable {
        case idle
        case connecting
        case code(message: String?)
        /// Allow is showing on the computer.
        case waiting
        /// Let in; the picture is on its way. The note says what holds it up.
        case starting(note: String?)
        case live
        /// It was live; getting it back by itself.
        case lost
        case ended(End)
    }

    enum End: Equatable {
        case denied, late, unreachable, address
        case noPicture(String?)
        case bye(String)
    }

    /// How long each step may take, in seconds, so none can stay for ever.
    enum Limit {
        static let connect = 10.0
        /// The computer itself gives up after 120.
        static let allow = 130.0
        static let offer = 20.0
        /// An extra display and, the first time, the video encoder.
        static let picture = 30.0
        /// A new offer after the picture failed.
        static let again = 8.0
    }

    @Published private(set) var phase: Phase = .idle
    @Published private(set) var video: RTCVideoTrack?
    @Published private(set) var stats = Telemetry()
    /// Behind enough to notice, for a few seconds.
    @Published private(set) var slow = false
    @Published private(set) var control = false
    /// Touches go to the computer (if it allows control).
    @Published var touch = true
    @Published private(set) var hasSound = false
    @Published var sound = true { didSet { audio?.isEnabled = sound } }
    @Published private(set) var host = ""
    @Published private(set) var paired = Store.load()
    @Published private(set) var address: Address?

    let tunnel: Tunnel
    private var socket: URLSessionWebSocketTask?
    private var peer: RTCPeerConnection?
    private var input: RTCDataChannel?
    private var auth: Auth?
    private var audio: RTCAudioTrack?
    private var firstFrame: FirstFrame?
    /// Finds the computer again when its address changed.
    var locate: ((_ service: String) async -> Address?)?
    private var service: String?
    private var welcomed = false
    /// It let us in once: after a drop, try again by itself.
    private var keepTrying = false
    private var pause = 0.3
    private var tries = 0
    /// The picture was on: show "lost" until it is again.
    private var wasLive = false
    private var pictureless = 0
    private var note: String?
    private var slowFor = 0
    private var pairedId: String?
    private var clock: Task<Void, Never>?
    private var previous: (bytes: Double, at: Double, emitted: Double, buffer: Double, decoded: Double, decode: Double)?
    private var ticking: Task<Void, Never>?
    /// The picture's port when it comes over the cable.
    private var cablePort: UInt16?
    var screen = ScreenInfo(w: 1024, h: 768, dpr: 2) {
        didSet { if welcomed, screen != oldValue { send(.screen(screen)) } }
    }

    private static let factory: RTCPeerConnectionFactory = {
        RTCInitializeSSL()
        // Sound only comes in: never touch the microphone.
        let sound = RTCAudioSessionConfiguration.webRTC()
        sound.category = AVAudioSession.Category.playback.rawValue
        sound.categoryOptions = .mixWithOthers
        sound.mode = AVAudioSession.Mode.moviePlayback.rawValue
        RTCAudioSessionConfiguration.setWebRTC(sound)
        let f = RTCPeerConnectionFactory(encoderFactory: nil, decoderFactory: RTCDefaultVideoDecoderFactory())
        // The USB cable's end is this device's loopback.
        let o = RTCPeerConnectionFactoryOptions()
        o.ignoreLoopbackNetworkAdapter = false
        f.setOptions(o)
        return f
    }()

    init(tunnel: Tunnel) {
        self.tunnel = tunnel
        super.init()
    }

    var active: Bool { phase != .idle }

    // MARK: one phase at a time, one clock

    /// The only place the phase changes.
    private func set(_ p: Phase, limit: Double? = nil, then: (@MainActor () -> Void)? = nil) {
        clock?.cancel()
        clock = nil
        if phase != p { phase = p }
        guard let limit, let then else { return }
        clock = Task {
            try? await Task.sleep(for: .seconds(limit))
            if !Task.isCancelled { then() }
        }
    }

    /// On the way back after a drop the page stays the same.
    private func progress(_ p: Phase, limit: Double, then: @escaping @MainActor () -> Void) {
        set(wasLive ? .lost : p, limit: limit, then: then)
    }

    // MARK: connecting

    func connect(to address: Address, token: String? = nil, known: Paired? = nil, service: String? = nil) {
        close()
        self.address = address
        let saved = known ?? paired.first { $0.address == address }
        auth = token.map(Auth.token) ?? saved.map { .device(id: $0.id, key: $0.key) }
        // New here: no code, the computer just asks its user.
        if auth == nil { auth = .ask }
        host = saved?.host ?? service ?? "your computer"
        self.service = service ?? saved?.service
        pairedId = saved?.id
        open()
    }

    /// The six digits typed by the user.
    func submit(code: String) {
        auth = .code(code)
        if socket == nil { open() } else {
            progress(.connecting, limit: Limit.connect) { [weak self] in self?.dropped() }
            hello()
        }
    }

    /// Try Again and Reconnect.
    func again() {
        guard let address else { return }
        if phase == .lost {
            hangUp()
            open()
        } else {
            connect(to: address, known: paired.first { $0.id == pairedId }, service: service)
        }
    }

    /// Back on screen: don't sit out the pause.
    func wake() {
        if phase == .lost, socket == nil { open() }
    }

    func forget(_ p: Paired) {
        paired.removeAll { $0.id == p.id }
        Store.save(paired)
    }

    func leave() {
        close()
        set(.idle)
    }

    private func open() {
        guard let address, let url = address.socket else {
            set(.ended(.address))
            return
        }
        guard auth != nil else {
            set(.code(message: nil))
            return
        }
        note = nil
        progress(.connecting, limit: Limit.connect) { [weak self] in self?.dropped() }
        welcomed = false
        let s = URLSession.shared.webSocketTask(with: url)
        // An offer is a few kilobytes.
        s.maximumMessageSize = 1 << 20
        socket = s
        s.resume()
        hello()
        listen(s)
    }

    private func hello() {
        guard let auth else { return }
        send(.hello(name: UIDevice.current.name, screen: screen, auth: auth))
    }

    private func send(_ m: Outbound) {
        guard let s = socket else { return }
        s.send(.string(m.text)) { e in
            // The read side reports a lost connection.
            if let e { NSLog("send: %@", "\(e)") }
        }
    }

    private func listen(_ s: URLSessionWebSocketTask) {
        Task { [weak self] in
            while true {
                do {
                    let m = try await s.receive()
                    guard let self, self.socket === s else { return }
                    if case let .string(text) = m, let msg = Inbound(text) { await self.handle(msg) }
                } catch {
                    guard let self, self.socket === s else { return }
                    self.dropped()
                    return
                }
            }
        }
    }

    /// The computer went away without saying goodbye, or doesn't answer.
    private func dropped() {
        // It hangs up on a slow typist; the code still works.
        if case .code = phase {
            socket = nil
            return
        }
        hangUp()
        guard keepTrying else {
            finish(.unreachable)
            return
        }
        let wait = pause
        pause = min(pause * 2, 15)
        tries += 1
        progress(.connecting, limit: wait) { [weak self] in self?.reopen() }
    }

    private func reopen() {
        // It may have a new address by now: ask the network by its name.
        guard tries > 2, let service, let locate, address?.isCable != true else {
            open()
            return
        }
        let before = address
        progress(.connecting, limit: Limit.connect) { [weak self] in self?.open() }
        Task { [weak self] in
            let found = await locate(service)
            guard let self, self.socket == nil, self.address == before, self.keepTrying else { return }
            if let found { self.address = found }
            self.open()
        }
    }

    private func handle(_ m: Inbound) async {
        switch m {
        case .needCode:
            // The link was used, or the computer forgot this device: ask there.
            if case let .device(id, _)? = auth, let old = paired.first(where: { $0.id == id }) { forget(old) }
            if auth == .ask {
                auth = nil
                set(.code(message: nil))
            } else {
                auth = .ask
                progress(.connecting, limit: Limit.connect) { [weak self] in self?.dropped() }
                hello()
            }
        case let .wrongCode(left):
            set(.code(message: left > 0 ? "That code didn't match. Try again." : "That code didn't match. The computer now shows a new one."))
        case let .wait(name):
            if let name { host = name }
            wasLive = false
            set(.waiting, limit: Limit.allow) { [weak self] in self?.finish(.late) }
        case let .denied(late):
            finish(late ? .late : .denied)
        case let .welcome(id, key, host, control):
            welcomed = true
            keepTrying = true
            pairedId = id
            self.host = host
            self.control = control
            if let address {
                if let key {
                    auth = .device(id: id, key: key)
                    paired.removeAll { $0.id == id }
                    paired.insert(Paired(id: id, key: key, host: host, address: address, service: service), at: 0)
                } else if let i = paired.firstIndex(where: { $0.id == id }) {
                    var p = paired.remove(at: i)
                    p.host = host
                    p.service = service ?? p.service
                    // The cable's address is the same for every computer.
                    if !address.isCable { p.address = address }
                    paired.insert(p, at: 0)
                }
                Store.save(paired)
            }
            progress(.starting(note: nil), limit: Limit.offer) { [weak self] in self?.pictureLate() }
            send(.screenStart)
        case let .offer(sdp):
            await answer(sdp)
        case let .control(on):
            control = on
        case let .notice(text):
            note = text
            // Same clock: only the words change.
            if case .starting = phase { phase = .starting(note: text) }
        case let .bye(reason):
            finish(.bye(reason))
        }
    }

    private func pictureLate() {
        pictureless += 1
        if pictureless < 2 { dropped() } else { finish(.noPicture(note)) }
    }

    private func finish(_ why: End) {
        close()
        set(.ended(why))
    }

    private func hangUp() {
        let s = socket
        socket = nil
        s?.cancel(with: .normalClosure, reason: nil)
        welcomed = false
        closePeer()
    }

    private func close() {
        hangUp()
        keepTrying = false
        wasLive = false
        control = false
        pause = 0.3
        tries = 0
        pictureless = 0
        note = nil
    }

    // MARK: the picture

    private func answer(_ sdp: String) async {
        closePeer()
        progress(.starting(note: note), limit: Limit.picture) { [weak self] in self?.pictureLate() }
        if address?.isCable == true, let port = Self.tcpPort(in: sdp) {
            // The computer listens on this port of its own; make it ours too.
            await tunnel.expose(port)
            cablePort = port
        }
        // Same network only: no STUN or TURN servers.
        let config = RTCConfiguration()
        config.iceServers = []
        config.sdpSemantics = .unifiedPlan
        config.tcpCandidatePolicy = .enabled
        config.continualGatheringPolicy = .gatherContinually
        let none = RTCMediaConstraints(mandatoryConstraints: nil, optionalConstraints: nil)
        guard let p = Self.factory.peerConnection(with: config, constraints: none, delegate: self) else {
            finish(.noPicture("This device couldn't start the picture."))
            return
        }
        peer = p
        do {
            try await p.setRemoteDescription(RTCSessionDescription(type: .offer, sdp: sdp))
            let a = try await p.answer(for: none)
            try await p.setLocalDescription(a)
            guard peer === p else { return }
            send(.answer(sdp: a.sdp))
        } catch {
            NSLog("offer: %@", "\(error)")
            if peer === p { finish(.noPicture("This device couldn't start the picture.")) }
        }
    }

    /// The port in the offer's TCP candidate, if the picture comes that way.
    nonisolated static func tcpPort(in sdp: String) -> UInt16? {
        for line in sdp.split(whereSeparator: \.isNewline) where line.hasPrefix("a=candidate:") {
            let w = line.split(separator: " ")
            if w.count > 5, w[2].lowercased() == "tcp" { return UInt16(w[5]) }
        }
        return nil
    }

    private func closePeer() {
        ticking?.cancel()
        ticking = nil
        previous = nil
        // The page keeps the last picture on screen.
        if let firstFrame { video?.remove(firstFrame) }
        firstFrame = nil
        video = nil
        audio = nil
        hasSound = false
        input = nil
        stats = Telemetry()
        slow = false
        slowFor = 0
        peer?.close()
        peer = nil
        if let port = cablePort { tunnel.close(port) }
        cablePort = nil
    }

    private func arrived(_ track: RTCVideoTrack) {
        video = track
        // "Live" is when a picture is really there, not when one was promised.
        let f = FirstFrame { [weak self, weak track] in
            guard let self, let track, self.video === track else { return }
            self.live()
        }
        firstFrame = f
        track.add(f)
        ticking = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                guard let self, let p = self.peer, !Task.isCancelled else { return }
                let report = await p.statistics()
                self.measure(report)
            }
        }
    }

    private func live() {
        if let firstFrame { video?.remove(firstFrame) }
        firstFrame = nil
        wasLive = true
        pictureless = 0
        pause = 0.3
        tries = 0
        set(.live)
    }

    /// The computer notices too and sends a new offer; if not, start over.
    private func pictureFailed() {
        closePeer()
        progress(.starting(note: nil), limit: Limit.again) { [weak self] in self?.dropped() }
    }

    nonisolated static func lagging(_ t: Telemetry) -> Bool { (t.rtt_ms ?? 0) > 80 || (t.delay_ms ?? 0) > 150 }

    private func measure(_ report: RTCStatisticsReport) {
        let all = report.statistics.values
        guard let v = all.first(where: { $0.type == "inbound-rtp" && $0.values["kind"] as? String == "video" }) else { return }
        func n(_ key: String) -> Double? { (v.values[key] as? NSNumber)?.doubleValue }
        var t = Telemetry()
        t.fps = n("framesPerSecond")
        t.dropped = n("framesDropped").map(Int.init)
        t.lost = n("packetsLost").map { max(0, Int($0)) }
        t.width = n("frameWidth").map(Int.init)
        t.height = n("frameHeight").map(Int.init)
        t.decoder = v.values["decoderImplementation"] as? String
        if let id = v.values["codecId"] as? String, let mime = report.statistics[id]?.values["mimeType"] as? String {
            t.codec = mime.replacingOccurrences(of: "video/", with: "")
        }
        let pair = all.first { $0.type == "candidate-pair" && ($0.values["nominated"] as? NSNumber)?.boolValue == true && $0.values["state"] as? String == "succeeded" }
        let rtt = (pair?.values["currentRoundTripTime"] as? NSNumber).map { $0.doubleValue * 1000 }
        t.rtt_ms = rtt
        let now = (bytes: n("bytesReceived") ?? 0, at: v.timestamp_us / 1000, emitted: n("jitterBufferEmittedCount") ?? 0, buffer: n("jitterBufferDelay") ?? 0, decoded: n("framesDecoded") ?? 0, decode: n("totalDecodeTime") ?? 0)
        if let b = previous, now.at > b.at {
            t.kbps = ((now.bytes - b.bytes) * 8 / (now.at - b.at)).rounded()
            var delay = (rtt ?? 0) / 2
            if now.emitted > b.emitted { delay += (now.buffer - b.buffer) / (now.emitted - b.emitted) * 1000 }
            if now.decoded > b.decoded { delay += (now.decode - b.decode) / (now.decoded - b.decoded) * 1000 }
            t.delay_ms = delay.rounded()
        }
        previous = now
        stats = t
        // Three seconds in a row, so one hiccup doesn't raise it.
        slowFor = Self.lagging(t) ? slowFor + 1 : 0
        slow = slowFor >= 3
        send(.stats(t))
    }

    // MARK: input

    func input(_ event: [String: Any]) {
        guard control, touch, let input, input.readyState == .open,
              let data = try? JSONSerialization.data(withJSONObject: event) else { return }
        input.sendData(RTCDataBuffer(data: data, isBinary: false))
    }
}

extension Session: RTCPeerConnectionDelegate {
    nonisolated func peerConnection(_ p: RTCPeerConnection, didGenerate c: RTCIceCandidate) {
        let m = Outbound.ice(candidate: c.sdp, mid: c.sdpMid, line: c.sdpMLineIndex)
        Task { @MainActor in if self.peer === p { self.send(m) } }
    }

    nonisolated func peerConnection(_ p: RTCPeerConnection, didAdd receiver: RTCRtpReceiver, streams _: [RTCMediaStream]) {
        if let track = receiver.track as? RTCVideoTrack {
            Task { @MainActor in if self.peer === p { self.arrived(track) } }
        } else if let track = receiver.track as? RTCAudioTrack {
            Task { @MainActor in
                guard self.peer === p else { return }
                track.isEnabled = self.sound
                self.audio = track
                self.hasSound = true
            }
        }
    }

    nonisolated func peerConnection(_ p: RTCPeerConnection, didOpen channel: RTCDataChannel) {
        guard channel.label == "input" else { return }
        Task { @MainActor in if self.peer === p { self.input = channel } }
    }

    nonisolated func peerConnection(_ p: RTCPeerConnection, didChange state: RTCPeerConnectionState) {
        guard state == .failed else { return }
        Task { @MainActor in if self.peer === p { self.pictureFailed() } }
    }

    nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCSignalingState) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didAdd _: RTCMediaStream) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didRemove _: RTCMediaStream) {}
    nonisolated func peerConnectionShouldNegotiate(_: RTCPeerConnection) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCIceConnectionState) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCIceGatheringState) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didRemove _: [RTCIceCandidate]) {}
}

/// Says once that a picture arrived.
private final class FirstFrame: NSObject, RTCVideoRenderer {
    private let seen: @MainActor () -> Void
    init(seen: @escaping @MainActor () -> Void) { self.seen = seen }
    func setSize(_: CGSize) {}
    func renderFrame(_ frame: RTCVideoFrame?) {
        guard frame != nil else { return }
        Task { @MainActor in self.seen() }
    }
}
