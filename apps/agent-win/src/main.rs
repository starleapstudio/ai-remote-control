//! Windows agent entrypoint placeholder.
//!
//! Phase 0 builds on all OSes so CI can compile the workspace.
//! Real Service + tray UI arrives with Issue #1+.

fn main() {
    println!(
        "agent-win phase0 stub; hw_encoder_probe={:?}; media_win_supported={}",
        iremote_media_win::probe_hw_encoder(),
        iremote_media_win::platform_supported()
    );
}
