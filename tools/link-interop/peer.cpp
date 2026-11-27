// A real SDK session, used only as a reference clock by the interop test.
#include <ableton/Link.hpp>
#include <memory>

namespace {
std::unique_ptr<ableton::Link> peer;
}

extern "C" __declspec(dllexport) int reference_start(double tempo) noexcept {
    try {
        peer = std::make_unique<ableton::Link>(tempo);
        peer->enable(true);
        return 1;
    } catch (...) {
        peer.reset();
        return 0;
    }
}

extern "C" __declspec(dllexport) int reference_read(double* tempo, double* phase) noexcept {
    try {
        if (!peer || peer->numPeers() != 0) {
            return 0; // Another real Link peer is on the LAN.
        }
        const auto state = peer->captureAppSessionState();
        *tempo = state.tempo();
        *phase = state.phaseAtTime(peer->clock().micros(), 1.0);
        return 1;
    } catch (...) {
        return 0;
    }
}

extern "C" __declspec(dllexport) void reference_stop() noexcept {
    peer.reset();
}
