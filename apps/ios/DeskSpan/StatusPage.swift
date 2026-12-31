// Everything that isn't the picture: waiting, the code, lost, and why it ended.
// A calm dark card, also over the last picture.

import SwiftUI

/// The colours around the picture, dark in both themes.
enum Calm {
    static let backdrop = Color(red: 15 / 255, green: 17 / 255, blue: 21 / 255)
    static let card = Color(red: 24 / 255, green: 27 / 255, blue: 34 / 255)
    static let line = Color.white.opacity(0.08)
    static let text = Color(red: 243 / 255, green: 244 / 255, blue: 246 / 255)
    static let slate = Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255)
    static let good = Color(red: 34 / 255, green: 197 / 255, blue: 94 / 255)
    static let warn = Color(red: 245 / 255, green: 158 / 255, blue: 11 / 255)
    static let stop = Color(red: 1, green: 122 / 255, blue: 128 / 255)
}

/// What the card says and offers.
struct Notice: Equatable {
    var title: String
    var text: String
    var busy = false
    var go: String?
    var close: String

    init(_ phase: Session.Phase, host: String) {
        switch phase {
        case .idle, .live: (title, text, close) = ("", "", "")
        case .connecting: (title, text, busy, close) = ("Connecting…", "", true, "Cancel")
        case let .code(message): (title, text, close) = ("Enter the code", message ?? "In DeskSpan on your computer, choose Another Computer to see it.", "Cancel")
        case .waiting: (title, text, busy, close) = ("Waiting for \(host)…", "Click Allow on your computer.", true, "Cancel")
        case let .starting(note): (title, text, busy, close) = ("Connected to \(host)", note ?? "Starting the picture…", true, "Cancel")
        case .lost: (title, text, busy, go, close) = ("Lost connection to \(host)", "Reconnecting by itself…", true, "Reconnect", "Close")
        case let .ended(why):
            go = "Try Again"
            close = "Close"
            switch why {
            case .denied: (title, text) = ("Not allowed", "\(host) said no. You can ask again.")
            case .late: (title, text) = ("Nobody answered", "Click Allow on \(host) when it asks.")
            case .unreachable: (title, text) = ("Can't find \(host)", "Check that DeskSpan is open there and that both are on the same Wi-Fi, or use a USB cable.")
            case .address: (title, text, go) = ("That address isn't right", "Scan the QR code on the computer instead.", nil)
            case let .noPicture(note): (title, text) = ("The picture didn't start", note ?? "Look at DeskSpan on your computer: it may need permission to show the screen.")
            case let .bye(reason): (title, text, go) = ("Disconnected", reason, "Reconnect")
            }
        }
    }
}

struct StatusPage: View {
    @EnvironmentObject private var session: Session
    /// A drop of a second or two only holds the picture still.
    @State private var shown = false
    @State private var code = ""
    @FocusState private var typing: Bool

    private var lost: Bool { session.phase == .lost }

    var body: some View {
        ZStack {
            (lost ? Color.black.opacity(0.65) : Calm.backdrop).ignoresSafeArea()
            card
        }
        .opacity(lost && !shown ? 0 : 1)
        .animation(.easeOut(duration: 0.25), value: shown)
        .task(id: lost) {
            shown = false
            try? await Task.sleep(for: .seconds(2))
            if !Task.isCancelled { shown = true }
        }
    }

    private var card: some View {
        let n = Notice(session.phase, host: session.host)
        return VStack(spacing: 0) {
            if n.busy { ProgressView().controlSize(.large).tint(Calm.text).padding(.bottom, 20) }
            Text(n.title).font(.title3.weight(.semibold))
            if !n.text.isEmpty { Text(n.text).foregroundStyle(Calm.slate).padding(.top, 8) }
            if case .code = session.phase { field.padding(.top, 22) }
            VStack(spacing: 6) {
                if let go = n.go { Button(go) { session.again() }.buttonStyle(Wide(filled: true)) }
                Button(n.close) { session.leave() }.buttonStyle(Wide(filled: false))
            }
            .padding(.top, 22)
        }
        .multilineTextAlignment(.center)
        .foregroundStyle(Calm.text)
        .padding(EdgeInsets(top: 32, leading: 26, bottom: 18, trailing: 26))
        .frame(maxWidth: 370)
        .background(Calm.card, in: .rect(cornerRadius: 24))
        .overlay(RoundedRectangle(cornerRadius: 24).strokeBorder(Calm.line))
        .padding(20)
        .environment(\.colorScheme, .dark)
    }

    private var field: some View {
        TextField("000000", text: $code)
            .keyboardType(.numberPad).textContentType(.oneTimeCode).focused($typing)
            .font(.system(size: 30, weight: .semibold).monospacedDigit())
            .frame(height: 60)
            .background(Calm.backdrop, in: .rect(cornerRadius: 16))
            .accessibilityLabel("The six digits")
            .onChange(of: code) {
                let digits = String(code.filter(\.isASCII).filter(\.isNumber).prefix(6))
                if digits != code { code = digits }
                if digits.count == 6 {
                    code = ""
                    session.submit(code: digits)
                }
            }
            .onAppear { typing = true }
    }
}

private struct Wide: ButtonStyle {
    let filled: Bool
    func makeBody(configuration c: Configuration) -> some View {
        c.label.font(.body.weight(.semibold))
            .frame(maxWidth: .infinity, minHeight: 48)
            .foregroundStyle(filled ? Calm.backdrop : Calm.slate)
            .background(filled ? Calm.text : .clear, in: .capsule)
            .contentShape(.capsule)
            .opacity(c.isPressed ? 0.7 : 1)
    }
}
