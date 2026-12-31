// Finding a computer: on the cable, on the network, paired before, or by its
// link or address.

import SwiftUI
import VisionKit

struct HomePage: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var tunnel: Tunnel
    @EnvironmentObject private var finder: Finder
    @State private var typed = ""
    @State private var scanning = false
    @State private var problem: String?
    @State private var resolving: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text("DeskSpan").font(.largeTitle.weight(.heavy)).foregroundStyle(Theme.text)

                if let port = tunnel.computerPort {
                    Button { session.connect(to: Address(host: "127.0.0.1", port: port), known: session.paired.first) } label: {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Computer on the USB cable").font(.headline)
                                Text("Fastest and steadiest").font(.subheadline)
                            }
                            Spacer()
                            Tag("USB-TUNNEL")
                        }
                        .padding(18)
                        .background(Theme.lime, in: .rect(cornerRadius: Theme.radiusCard))
                        .foregroundStyle(Theme.onLime)
                    }
                    .buttonStyle(.plain)
                }

                Card("Ready to be a screen") {
                    Text("On your computer, open DeskSpan and choose “\(UIDevice.current.name)”. Or choose the computer here.")
                        .font(.subheadline).foregroundStyle(Theme.text2)
                }

                Card("Computers nearby") {
                    if finder.computers.isEmpty {
                        Text(finder.blocked ? "Turn on Local Network for DeskSpan in Settings, Privacy & Security." : "Looking… Open DeskSpan on a computer on the same Wi-Fi. No Wi-Fi? Connect the computer to this device's hotspot.")
                            .font(.subheadline).foregroundStyle(Theme.text2)
                    }
                    ForEach(finder.computers) { c in
                        Line(title: c.shown, detail: resolving == c.id ? "Connecting…" : nil) { open(c) }
                    }
                }

                if !session.paired.isEmpty {
                    Card("Paired computers") {
                        ForEach(session.paired) { p in
                            Line(title: p.host, detail: p.address.isCable ? "By USB cable" : p.address.text) { session.connect(to: p.address, known: p) }
                                .contextMenu { Button("Forget", systemImage: "trash", role: .destructive) { session.forget(p) } }
                        }
                    }
                }

                Card("Another way") {
                    if DataScannerViewController.isSupported {
                        Button("Scan the QR code", systemImage: "qrcode.viewfinder") { scanning = true }
                            .buttonStyle(Pill(filled: true))
                    }
                    HStack {
                        TextField("Address, like 192.168.1.5", text: $typed)
                            .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL)
                            .padding(.horizontal, 12).frame(height: 44)
                            .background(Theme.well, in: .rect(cornerRadius: Theme.radius))
                            .onSubmit(connectTyped)
                        Button("Connect", action: connectTyped).buttonStyle(Pill(filled: false)).disabled(typed.isEmpty)
                    }
                    if let problem { Text(problem).font(.subheadline).foregroundStyle(Theme.red) }
                }
            }
            .frame(maxWidth: 620)
            .padding(20)
            .frame(maxWidth: .infinity)
        }
        .sheet(isPresented: $scanning) {
            Scanner { text in
                scanning = false
                go(text)
            }
            .ignoresSafeArea()
        }
    }

    private func connectTyped() { go(typed) }

    private func go(_ text: String) {
        guard let (address, token) = Address.parse(text) else {
            problem = "That isn't a DeskSpan address. It looks like 192.168.1.5:47800."
            return
        }
        problem = nil
        session.connect(to: address, token: token)
    }

    private func open(_ c: Finder.Computer) {
        resolving = c.id
        Task {
            let address = await finder.resolve(c)
            resolving = nil
            guard let address else {
                problem = "\(c.name) didn't answer. Check that DeskSpan is still sharing there."
                return
            }
            // It may have a new address since last time: go by its key.
            session.connect(to: address, known: session.paired.first { $0.address == address } ?? session.paired.first { $0.service == c.name }, service: c.name)
        }
    }
}

/// Everything between choosing a computer and the picture.
struct StatusPage: View {
    @EnvironmentObject private var session: Session
    @State private var code = ""
    @FocusState private var typing: Bool

    var body: some View {
        VStack(spacing: 16) {
            switch session.phase {
            case let .connecting(text), let .connected(text):
                ProgressView()
                Text(text)
            case .waiting:
                Text("Click Allow on the computer").font(.title2.weight(.bold))
                Text("DeskSpan there is asking whether “\(UIDevice.current.name)” may connect.").foregroundStyle(Theme.text2)
            case let .code(message):
                Text("Type the code from the computer").font(.title2.weight(.bold))
                Text(message ?? "It's under the QR code, on the Share screen page.").foregroundStyle(Theme.text2)
                TextField("000000", text: $code)
                    .keyboardType(.numberPad).textContentType(.oneTimeCode).focused($typing)
                    .font(.system(size: 34, weight: .bold, design: .monospaced)).multilineTextAlignment(.center)
                    .frame(width: 220, height: 64)
                    .background(Theme.well, in: .rect(cornerRadius: Theme.radius))
                    .onChange(of: code) {
                        let digits = String(code.filter(\.isASCII).filter(\.isNumber).prefix(6))
                        if digits != code { code = digits }
                        if digits.count == 6 {
                            code = ""
                            session.submit(code: digits)
                        }
                    }
                    .onAppear { typing = true }
            case let .ended(why):
                Text(why)
                if let a = session.address { Button("Try again") { session.connect(to: a) }.buttonStyle(Pill(filled: true)) }
            case .idle, .live:
                EmptyView()
            }
            Button("Back") { session.leave() }.buttonStyle(Pill(filled: false))
        }
        .multilineTextAlignment(.center)
        .foregroundStyle(Theme.text)
        .padding(28)
        .frame(maxWidth: 440)
        .background(Theme.group, in: .rect(cornerRadius: Theme.radiusCard))
        .padding(20)
    }
}

// MARK: pieces (packages/ui/SPEC.md)

struct Card<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content
    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.headline).foregroundStyle(Theme.text)
            content
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.group, in: .rect(cornerRadius: Theme.radiusCard))
    }
}

struct Line: View {
    let title: String
    let detail: String?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).foregroundStyle(Theme.text)
                    if let detail { Text(detail).font(.footnote.monospaced()).foregroundStyle(Theme.text2) }
                }
                Spacer()
                Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.text3)
            }
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

struct Tag: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(text).font(.caption.monospaced().weight(.semibold))
            .padding(.horizontal, 8).padding(.vertical, 4)
            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(.primary.opacity(0.25)))
    }
}

struct Pill: ButtonStyle {
    let filled: Bool
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration c: Configuration) -> some View {
        c.label.font(.body.weight(.semibold))
            .padding(.horizontal, 18).frame(minHeight: 44)
            .foregroundStyle(filled ? Theme.accentText : Theme.text)
            .background(filled ? Theme.accent : Theme.well, in: .capsule)
            .opacity(!enabled ? 0.45 : c.isPressed ? 0.8 : 1)
    }
}

/// The camera, looking for DeskSpan's QR code.
private struct Scanner: UIViewControllerRepresentable {
    let found: (String) -> Void

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let c = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], isHighlightingEnabled: true)
        c.delegate = context.coordinator
        do { try c.startScanning() } catch { NSLog("scanner: %@", "\(error)") }
        return c
    }

    func updateUIViewController(_: DataScannerViewController, context _: Context) {}
    func makeCoordinator() -> Watcher { Watcher(found: found) }

    @MainActor final class Watcher: NSObject, DataScannerViewControllerDelegate {
        let found: (String) -> Void
        private var done = false
        init(found: @escaping (String) -> Void) { self.found = found }

        func dataScanner(_: DataScannerViewController, didAdd items: [RecognizedItem], allItems _: [RecognizedItem]) {
            for case let .barcode(b) in items {
                // Other QR codes in view are left alone.
                guard !done, let text = b.payloadStringValue, Address.parse(text)?.token != nil else { continue }
                done = true
                found(text)
            }
        }
    }
}
