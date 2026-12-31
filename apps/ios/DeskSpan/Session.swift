// One connection to a computer: pairing and signalling over a WebSocket, then
// the picture, sound and input over WebRTC (decoded by VideoToolbox).

import AVFAudio
import SwiftUI
import WebRTC

@MainActor
final class Session: NSObject, ObservableObject {
    enum Phase: Equatable {
        case idle
        case connecting(String)
        case code(message: String?)
        /// Allow is showing on the computer.
        case waiting
        /// Connected; the picture is off or on its way.
        case connected(String)
        case live
        case ended(String)
    }

    @Published private(set) var phase: Phase = .idle
    @Published private(set) var video: RTCVideoTrack?
    @Published private(set) var stats = Telemetry()
    @Published private(set) var control = false
    @Published private(set) var paired = Store.load()
    @Published private(set) var address: Address?

    let tunnel: Tunnel
    private var socket: URLSessionWebSocketTask?
    private var peer: RTCPeerConnection?
    private var input: RTCDataChannel?
    private var auth: Auth?
    private var host = ""
    private var service: String?
    private var welcomed = false
    /// It let us in once: after a drop, try again by itself.
    private var keepTrying = false
    private var retry = 1.0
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

    // MARK: connecting

    func connect(to address: Address, token: String? = nil, known: Paired? = nil, service: String? = nil) {
        close()
        self.address = address
        let saved = known ?? paired.first { $0.address == address }
        auth = token.map(Auth.token) ?? saved.map { .device(id: $0.id, key: $0.key) }
        // New here: no code, the computer just asks its user.
        if auth == nil { auth = .ask }
        host = saved?.host ?? service ?? address.text
        self.service = service ?? saved?.service
        open()
    }

    /// The six digits typed by the user.
    func submit(code: String) {
        auth = .code(code)
        phase = .connecting("Checking the code…")
        if socket == nil { open() } else { hello() }
    }

    func forget(_ p: Paired) {
        paired.removeAll { $0.id == p.id }
        Store.save(paired)
    }

    func leave() {
        close()
        phase = .idle
    }

    private func open() {
        guard let address, let url = address.socket else {
            phase = .ended("That address isn't right.")
            return
        }
        guard auth != nil else {
            phase = .code(message: nil)
            return
        }
        phase = .connecting("Connecting to \(host)…")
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

    /// The computer went away without saying goodbye.
    private func dropped() {
        socket = nil
        welcomed = false
        closePeer()
        guard keepTrying else {
            phase = .ended("Can't reach \(host). Check that DeskSpan is sharing there and that this device is on the same network.")
            return
        }
        phase = .connecting("Connection lost. Trying again…")
        let wait = retry
        retry = min(retry * 2, 15)
        let expected = address
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(wait))
            guard let self, self.socket == nil, self.address == expected, case .connecting = self.phase else { return }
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
                phase = .code(message: nil)
            } else {
                auth = .ask
                hello()
            }
        case let .wrongCode(left):
            phase = .code(message: left > 0 ? "That code didn't match. \(left) \(left == 1 ? "try" : "tries") left." : "The computer made a new code. Type the new one.")
        case .wait:
            phase = .waiting
        case .denied:
            finish("The computer said no.")
        case let .welcome(id, key, host, control):
            welcomed = true
            keepTrying = true
            retry = 1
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
            phase = .connected("Starting the picture…")
            send(.screenStart)
        case let .offer(sdp):
            await answer(sdp)
        case let .control(on):
            control = on
        case let .notice(text):
            if phase != .live { phase = .connected(text) }
        case let .bye(reason):
            finish(reason)
        }
    }

    private func finish(_ why: String) {
        close()
        phase = .ended(why)
    }

    private func close() {
        let s = socket
        socket = nil
        s?.cancel(with: .normalClosure, reason: nil)
        closePeer()
        welcomed = false
        keepTrying = false
        control = false
        retry = 1
    }

    // MARK: the picture

    private func answer(_ sdp: String) async {
        closePeer()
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
            phase = .connected("This device couldn't start the picture.")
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
            phase = .connected("This device couldn't start the picture.")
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
        video = nil
        input = nil
        stats = Telemetry()
        peer?.close()
        peer = nil
        if let port = cablePort { tunnel.close(port) }
        cablePort = nil
    }

    private func live(_ track: RTCVideoTrack) {
        video = track
        phase = .live
        ticking = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                guard let self, let p = self.peer, !Task.isCancelled else { return }
                let report = await p.statistics()
                self.measure(report)
            }
        }
    }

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
        send(.stats(t))
    }

    // MARK: input

    func input(_ event: [String: Any]) {
        guard control, let input, input.readyState == .open,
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
        guard let track = receiver.track as? RTCVideoTrack else { return }
        Task { @MainActor in if self.peer === p { self.live(track) } }
    }

    nonisolated func peerConnection(_ p: RTCPeerConnection, didOpen channel: RTCDataChannel) {
        guard channel.label == "input" else { return }
        Task { @MainActor in if self.peer === p { self.input = channel } }
    }

    nonisolated func peerConnection(_ p: RTCPeerConnection, didChange state: RTCPeerConnectionState) {
        guard state == .failed else { return }
        // The computer notices too and sends a new offer.
        Task { @MainActor in if self.peer === p { self.phase = .connected("The picture stopped. Reconnecting…") } }
    }

    nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCSignalingState) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didAdd _: RTCMediaStream) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didRemove _: RTCMediaStream) {}
    nonisolated func peerConnectionShouldNegotiate(_: RTCPeerConnection) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCIceConnectionState) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCIceGatheringState) {}
    nonisolated func peerConnection(_: RTCPeerConnection, didRemove _: [RTCIceCandidate]) {}
}
