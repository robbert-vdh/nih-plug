#![cfg(feature = "vst3")]

use nih_plug::prelude::*;
use nih_plug::wrapper::vst3::Wrapper;
use std::sync::{Arc, Mutex};
use vst3_sys::base::kResultOk;
use vst3_sys::vst::{IAudioProcessor, IComponent, ProcessModes, ProcessSetup, SymbolicSampleSizes};

static INITIALIZATIONS: Mutex<Vec<ProcessMode>> = Mutex::new(Vec::new());

#[derive(Default, Params)]
struct ModeProbe {}

impl Plugin for ModeProbe {
    const NAME: &'static str = "Mode probe";
    const VENDOR: &'static str = "Test";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = "1.0.0";
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout::const_default()];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        Arc::new(Self::default())
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        INITIALIZATIONS.lock().unwrap().push(config.process_mode);
        true
    }

    fn process(
        &mut self,
        _buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        unreachable!()
    }
}

impl Vst3Plugin for ModeProbe {
    const VST3_CLASS_ID: [u8; 16] = *b"ProcessModeProbe";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx];
}

#[test]
fn initialize_sees_the_current_vst3_process_mode() {
    let wrapper = Wrapper::<ModeProbe>::new();
    for mode in [
        ProcessModes::kRealtime,
        ProcessModes::kOffline,
        ProcessModes::kRealtime,
        ProcessModes::kPrefetch,
    ] {
        let setup = ProcessSetup {
            process_mode: mode as i32,
            symbolic_sample_size: SymbolicSampleSizes::kSample32 as i32,
            max_samples_per_block: 512,
            sample_rate: 48000.0,
        };
        // SAFETY: The setup lives through the call and the component is inactive at each setup.
        unsafe {
            assert_eq!(wrapper.setup_processing(&setup), kResultOk);
            assert_eq!(wrapper.set_active(1), kResultOk);
            assert_eq!(wrapper.set_active(0), kResultOk);
        }
    }

    use ProcessMode::*;
    assert_eq!(
        *INITIALIZATIONS.lock().unwrap(),
        [Realtime, Offline, Realtime, Buffered]
    );
}
