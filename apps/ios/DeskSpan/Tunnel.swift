// The USB cable. The computer keeps a few spare connections open to this app
// (Apple's USB link only works in that direction). When something here wants
// to reach the computer's port N, it connects to N on this device's own
// loopback; we take a spare, ask the computer for port N, and join the two.
// See packages/protocol/src/frame.rs.

import Foundation
import Network

@MainActor
final class Tunnel: ObservableObject {
    /// One port on the device, so one tunnel.
    static let shared = Tunnel()
    private init() {}

    /// DeskSpan's port on the computer at the other end of the cable.
    @Published private(set) var computerPort: UInt16?

    private var door: NWListener?
    private var spares: [NWConnection] = []
    private var local: [UInt16: NWListener] = [:]
    /// Waiting for a spare, with the port each one wants.
    private var waiting: [(NWConnection, UInt16)] = []

    /// Only from this device itself: the cable arrives there too.
    private static var loopback: NWParameters {
        let tcp = NWProtocolTCP.Options()
        tcp.noDelay = true
        let p = NWParameters(tls: nil, tcp: tcp)
        p.requiredInterfaceType = .loopback
        p.allowLocalEndpointReuse = true
        return p
    }

    func start() {
        guard door == nil, let port = NWEndpoint.Port(rawValue: TunnelBytes.port) else { return }
        do {
            let l = try NWListener(using: Self.loopback, on: port)
            l.newConnectionHandler = { [weak self] c in Task { @MainActor in self?.greet(c) } }
            l.stateUpdateHandler = { [weak self] state in
                guard case let .failed(e) = state else { return }
                NSLog("USB cable: %@", "\(e)")
                Task { @MainActor in self?.stop() }
            }
            l.start(queue: .main)
            door = l
        } catch {
            NSLog("USB cable: %@", "\(error)")
        }
    }

    /// In the background iOS closes listeners anyway; start again on return.
    func stop() {
        door?.cancel()
        door = nil
        local.values.forEach { $0.cancel() }
        local = [:]
        (spares + waiting.map(\.0)).forEach { $0.cancel() }
        spares = []
        waiting = []
        computerPort = nil
    }

    private func greet(_ c: NWConnection) {
        c.stateUpdateHandler = { [weak self, weak c] state in
            switch state {
            case .failed, .cancelled:
                Task { @MainActor in if let c { self?.lost(c) } }
            default: break
            }
        }
        c.start(queue: .main)
        c.receive(minimumIncompleteLength: TunnelBytes.size, maximumLength: TunnelBytes.size) { [weak self] data, _, _, _ in
            Task { @MainActor in
                guard let self, let data, let port = TunnelBytes.parseHello(data) else {
                    c.cancel()
                    return
                }
                if self.computerPort != port {
                    self.computerPort = port
                    await self.expose(port)
                }
                self.spares.append(c)
                self.serve()
                self.watch(c)
            }
        }
    }

    /// Notice a spare that closes while it waits (cable unplugged). Nothing
    /// arrives on it before we ask for a port, so reading here is safe.
    private func watch(_ c: NWConnection) {
        c.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, done, error in
            Task { @MainActor in
                guard let self else { return }
                if let pipe = self.pipes[ObjectIdentifier(c)] {
                    pipe.first(data, done: done, error: error)
                } else if done || error != nil {
                    c.cancel()
                    self.lost(c)
                }
            }
        }
    }

    private func lost(_ c: NWConnection) {
        spares.removeAll { $0 === c }
        pipes[ObjectIdentifier(c)] = nil
        // The computer replaces a used spare at once; none for a while means
        // the cable is out.
        guard spares.isEmpty else { return }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(3))
            guard let self, self.spares.isEmpty, self.pipes.isEmpty else { return }
            self.computerPort = nil
        }
    }

    /// Make the computer's `port` reachable at 127.0.0.1:`port` here.
    func expose(_ port: UInt16) async {
        guard local[port] == nil, let p = NWEndpoint.Port(rawValue: port) else { return }
        do {
            let l = try NWListener(using: Self.loopback, on: p)
            l.newConnectionHandler = { [weak self] c in
                Task { @MainActor in
                    self?.waiting.append((c, port))
                    self?.serve()
                }
            }
            local[port] = l
            await withCheckedContinuation { (k: CheckedContinuation<Void, Never>) in
                l.stateUpdateHandler = { [weak l] state in
                    switch state {
                    case .ready, .failed, .cancelled:
                        // Told once: a continuation may resume only once.
                        l?.stateUpdateHandler = nil
                        k.resume()
                    default: break
                    }
                }
                l.start(queue: .main)
            }
        } catch {
            NSLog("USB cable, port %d: %@", Int(port), "\(error)")
        }
    }

    func close(_ port: UInt16) {
        local.removeValue(forKey: port)?.cancel()
    }

    // MARK: joining two connections

    private var pipes: [ObjectIdentifier: Pipe] = [:]

    private func serve() {
        while !waiting.isEmpty, !spares.isEmpty {
            let (here, port) = waiting.removeFirst()
            let cable = spares.removeFirst()
            let pipe = Pipe(here: here, cable: cable) { [weak self] in
                Task { @MainActor in self?.lost(cable) }
            }
            pipes[ObjectIdentifier(cable)] = pipe
            cable.send(content: TunnelBytes.open(port), completion: .contentProcessed { _ in })
            pipe.start()
        }
    }
}

/// Copies both ways until either side closes.
private final class Pipe {
    private let here: NWConnection
    private let cable: NWConnection
    private let ended: () -> Void
    private var over = false

    init(here: NWConnection, cable: NWConnection, ended: @escaping () -> Void) {
        self.here = here
        self.cable = cable
        self.ended = ended
    }

    func start() {
        here.stateUpdateHandler = { [weak self] state in
            switch state {
            case .failed, .cancelled: self?.end()
            default: break
            }
        }
        here.start(queue: .main)
        copy(from: here, to: cable)
        // The other direction starts with the read Tunnel.watch already has open.
    }

    func first(_ data: Data?, done: Bool, error: NWError?) {
        pass(data, done: done, error: error, from: cable, to: here)
    }

    private func copy(from a: NWConnection, to b: NWConnection) {
        a.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, done, error in
            self?.pass(data, done: done, error: error, from: a, to: b)
        }
    }

    private func pass(_ data: Data?, done: Bool, error: NWError?, from a: NWConnection, to b: NWConnection) {
        guard let data, !data.isEmpty else {
            if done || error != nil { end() } else { copy(from: a, to: b) }
            return
        }
        // Read on only once this has gone out, so nothing piles up here.
        b.send(content: data, completion: .contentProcessed { [weak self] failed in
            guard let self else { return }
            if failed != nil || done || error != nil { self.end() } else { self.copy(from: a, to: b) }
        })
    }

    private func end() {
        guard !over else { return }
        over = true
        here.cancel()
        cable.cancel()
        ended()
    }
}
