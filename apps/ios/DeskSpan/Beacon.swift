// "This device is here": while the app is open, computers on the network can
// find it (Bonjour, "_deskspan-screen._tcp", or by trying addresses) and ask
// it to be their screen. One JSON line each way; packages/protocol.

import Foundation
import Network
import UIKit

struct Invite: Equatable, Identifiable {
    let id = UUID()
    let host: String
    let address: Address
    let token: String
}

enum BeaconMessage: Equatable {
    case who
    case invite(host: String, port: UInt16, token: String)

    init?(_ line: Data) {
        guard let o = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { return nil }
        switch o["t"] as? String {
        case "who": self = .who
        case "invite":
            guard let host = o["host"] as? String, let port = (o["port"] as? Int).flatMap(UInt16.init(exactly:)), port > 0,
                  let token = o["token"] as? String, !token.isEmpty else { return nil }
            self = .invite(host: String(host.filter { !$0.isNewline }.prefix(60)), port: port, token: token)
        default: return nil
        }
    }

    static func screen(name: String, kind: String) -> [String: String] { ["t": "screen", "name": name, "kind": kind] }
    static let coming = ["t": "coming"]
    static let no = ["t": "no"]
}

@MainActor
final class Beacon: ObservableObject {
    /// A computer asking; one at a time.
    @Published private(set) var invite: Invite?
    static let port: NWEndpoint.Port = 47111
    private var listener: NWListener?
    private var asking: NWConnection?
    /// Computers that were turned away, and until when they are ignored.
    private var quiet: [String: Date] = [:]

    private var kind: String { UIDevice.current.userInterfaceIdiom == .pad ? "ipad" : "iphone" }

    func start() {
        guard listener == nil else { return }
        let p = NWParameters.tcp
        p.allowLocalEndpointReuse = true
        let l: NWListener
        do { l = try NWListener(using: p, on: Self.port) } catch {
            NSLog("beacon: %@", "\(error)")
            return
        }
        let name = UIDevice.current.name
        l.service = NWListener.Service(name: name, type: "_deskspan-screen._tcp", txtRecord: NWTXTRecord(["name": name, "kind": kind]))
        l.newConnectionHandler = { [weak self] c in Task { @MainActor in self?.accept(c) } }
        l.stateUpdateHandler = { [weak self, weak l] state in
            guard case let .failed(e) = state else { return }
            NSLog("beacon: %@", "\(e)")
            Task { @MainActor in
                // The app starts it again when it comes to the front.
                if let self, self.listener === l { self.stop() }
            }
        }
        l.start(queue: .main)
        listener = l
    }

    func stop() {
        listener?.cancel()
        listener = nil
        asking?.cancel()
        asking = nil
        invite = nil
    }

    /// The person's answer. The invite comes back when there still is one.
    func answer(_ yes: Bool) -> Invite? {
        guard let i = invite, let c = asking else { return nil }
        invite = nil
        asking = nil
        if !yes { quiet[i.address.host] = .now + 30 }
        reply(yes ? BeaconMessage.coming : BeaconMessage.no, on: c)
        return yes ? i : nil
    }

    private func accept(_ c: NWConnection) {
        guard case let .hostPort(host, _) = c.endpoint, let ip = Self.nearby(host) else { return c.cancel() }
        c.start(queue: .main)
        // Someone who connects and says nothing doesn't stay.
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) { [weak self, weak c] in
            if let self, let c, self.asking !== c { c.cancel() }
        }
        read(c, Data()) { [weak self] line in
            guard let self else { return c.cancel() }
            switch BeaconMessage(line) {
            case .who: self.reply(BeaconMessage.screen(name: UIDevice.current.name, kind: self.kind), on: c)
            case let .invite(host, port, token):
                guard self.asking == nil, (self.quiet[ip] ?? .distantPast) < .now else { return self.reply(BeaconMessage.no, on: c) }
                self.asking = c
                self.invite = Invite(host: host, address: Address(host: ip, port: port), token: token)
                self.watch(c)
            case nil: c.cancel()
            }
        }
    }

    /// The computer stopped waiting: take the question away.
    private func watch(_ c: NWConnection) {
        c.receive(minimumIncompleteLength: 1, maximumLength: 64) { [weak self] _, _, _, _ in
            Task { @MainActor in
                guard let self, self.asking === c else { return }
                self.asking = nil
                self.invite = nil
                c.cancel()
            }
        }
    }

    private func read(_ c: NWConnection, _ sofar: Data, then: @escaping @MainActor (Data) -> Void) {
        c.receive(minimumIncompleteLength: 1, maximumLength: 4096) { [weak self] data, _, ended, error in
            Task { @MainActor in
                let all = sofar + (data ?? Data())
                if let end = all.firstIndex(of: 10) { return then(Data(all[..<end])) }
                guard let self, !ended, error == nil, all.count < 4096 else { return c.cancel() }
                self.read(c, all, then: then)
            }
        }
    }

    private func reply(_ m: [String: String], on c: NWConnection) {
        guard var line = try? JSONEncoder().encode(m) else { return c.cancel() }
        line.append(10)
        c.send(content: line, contentContext: .finalMessage, isComplete: true, completion: .contentProcessed { _ in c.cancel() })
    }

    /// The IPv4 address, if it is on a home or office network.
    nonisolated static func nearby(_ host: NWEndpoint.Host) -> String? {
        let ip: IPv4Address
        switch host {
        case let .ipv4(a): ip = a
        case let .ipv6(a):
            guard let a = a.asIPv4 else { return nil }
            ip = a
        default: return nil
        }
        let b = [UInt8](ip.rawValue)
        guard b[0] == 10 || (b[0] == 172 && (16 ... 31).contains(b[1])) || (b[0] == 192 && b[1] == 168) || (b[0] == 169 && b[1] == 254) || b[0] == 127 else { return nil }
        return b.map(String.init).joined(separator: ".")
    }
}
