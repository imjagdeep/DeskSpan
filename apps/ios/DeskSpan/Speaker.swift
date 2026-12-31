import AudioToolbox
import AVFAudio
import WebRTC

/// The computer's sound, played and nothing else. WebRTC's own device also
/// opens the microphone; iPadOS ends an app that does so without asking for it,
/// and DeskSpan has no use for one.
///
/// WebRTC calls this from one thread of its own; only the render callback runs
/// on the audio thread, and it is stopped before anything it uses goes away.
final class Speaker: NSObject, RTCAudioDevice, @unchecked Sendable {
    private static let rate = 48_000.0
    private static let channels = 2

    private var delegate: (any RTCAudioDeviceDelegate)?
    private var pull: RTCAudioDeviceGetPlayoutDataBlock?
    private var unit: AudioUnit?
    private var observer: (any NSObjectProtocol)?

    private(set) var isInitialized = false
    private(set) var isPlayoutInitialized = false
    private(set) var isPlaying = false

    let deviceOutputSampleRate = Speaker.rate
    let outputNumberOfChannels = Speaker.channels
    var outputIOBufferDuration: TimeInterval { AVAudioSession.sharedInstance().ioBufferDuration }
    var outputLatency: TimeInterval { AVAudioSession.sharedInstance().outputLatency }

    // No microphone.
    let deviceInputSampleRate = Speaker.rate
    let inputNumberOfChannels = 1
    let inputIOBufferDuration: TimeInterval = 0.01
    let inputLatency: TimeInterval = 0
    let isRecordingInitialized = false
    let isRecording = false
    func initializeRecording() -> Bool { false }
    func startRecording() -> Bool { false }
    func stopRecording() -> Bool { true }

    func initialize(with delegate: any RTCAudioDeviceDelegate) -> Bool {
        self.delegate = delegate
        pull = delegate.getPlayoutData
        // After a call or an alarm the system leaves the sound stopped.
        observer = NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification, object: nil, queue: nil
        ) { [weak self] note in
            guard let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
                  AVAudioSession.InterruptionType(rawValue: raw) == .ended else { return }
            self?.delegate?.dispatchAsync { self?.resume() }
        }
        isInitialized = true
        return true
    }

    func terminateDevice() -> Bool {
        _ = stopPlayout()
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
        pull = nil
        delegate = nil
        isInitialized = false
        return true
    }

    func initializePlayout() -> Bool {
        if isPlayoutInitialized { return true }
        do {
            // Play next to other apps' sound, and with the silent switch on.
            try AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback, options: .mixWithOthers)
        } catch {
            NSLog("DeskSpan: no sound session: %@", error.localizedDescription)
            return false
        }
        var what = AudioComponentDescription(
            componentType: kAudioUnitType_Output, componentSubType: kAudioUnitSubType_RemoteIO,
            componentManufacturer: kAudioUnitManufacturer_Apple, componentFlags: 0, componentFlagsMask: 0)
        var made: AudioUnit?
        guard let component = AudioComponentFindNext(nil, &what),
              AudioComponentInstanceNew(component, &made) == noErr, let made else { return false }
        // 16-bit interleaved, as WebRTC hands it over.
        let frame = UInt32(2 * Speaker.channels)
        var format = AudioStreamBasicDescription(
            mSampleRate: Speaker.rate, mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
            mBytesPerPacket: frame, mFramesPerPacket: 1, mBytesPerFrame: frame,
            mChannelsPerFrame: UInt32(Speaker.channels), mBitsPerChannel: 16, mReserved: 0)
        var render = AURenderCallbackStruct(
            inputProc: { me, flags, time, bus, frames, data in
                guard let data else { return noErr }
                return Unmanaged<Speaker>.fromOpaque(me).takeUnretainedValue()
                    .fill(flags, time, Int(bus), frames, data)
            },
            inputProcRefCon: Unmanaged.passUnretained(self).toOpaque())
        let ok = AudioUnitSetProperty(made, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0,
                                      &format, UInt32(MemoryLayout.size(ofValue: format))) == noErr
            && AudioUnitSetProperty(made, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0,
                                    &render, UInt32(MemoryLayout.size(ofValue: render))) == noErr
            && AudioUnitInitialize(made) == noErr
        guard ok else {
            AudioComponentInstanceDispose(made)
            return false
        }
        unit = made
        isPlayoutInitialized = true
        return true
    }

    func startPlayout() -> Bool {
        guard isPlayoutInitialized else { return false }
        isPlaying = true
        // Without sound the picture still goes on.
        resume()
        return true
    }

    func stopPlayout() -> Bool {
        isPlaying = false
        isPlayoutInitialized = false
        guard let unit else { return true }
        AudioOutputUnitStop(unit)
        AudioUnitUninitialize(unit)
        AudioComponentInstanceDispose(unit)
        self.unit = nil
        do {
            try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        } catch {
            NSLog("DeskSpan: sound session stayed on: %@", error.localizedDescription)
        }
        return true
    }

    private func resume() {
        guard isPlaying, let unit else { return }
        do {
            try AVAudioSession.sharedInstance().setActive(true)
        } catch {
            NSLog("DeskSpan: no sound: %@", error.localizedDescription)
            return
        }
        let status = AudioOutputUnitStart(unit)
        if status != noErr { NSLog("DeskSpan: sound didn't start (%d)", status) }
    }

    private func fill(_ flags: UnsafeMutablePointer<AudioUnitRenderActionFlags>, _ time: UnsafePointer<AudioTimeStamp>,
                      _ bus: Int, _ frames: UInt32, _ data: UnsafeMutablePointer<AudioBufferList>) -> OSStatus {
        if let pull, pull(flags, time, bus, frames, data) == noErr { return noErr }
        for b in UnsafeMutableAudioBufferListPointer(data) { if let p = b.mData { memset(p, 0, Int(b.mDataByteSize)) } }
        flags.pointee.insert(.unitRenderAction_OutputIsSilence)
        return noErr
    }
}
