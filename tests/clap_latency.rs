use clap_sys::ext::latency::{clap_host_latency, clap_plugin_latency, CLAP_EXT_LATENCY};
use clap_sys::host::clap_host;
use clap_sys::version::CLAP_VERSION;
use nih_plug::prelude::*;
use nih_plug::wrapper::clap::Wrapper;
use std::cell::Cell;
use std::ffi::{c_char, c_void, CStr};
use std::sync::Arc;

#[derive(Default, Params)]
struct Probe {}

impl Plugin for Probe {
    const NAME: &'static str = "Latency probe";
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
        context: &mut impl InitContext<Self>,
    ) -> bool {
        // One activation leaves the previous request alone. Another one fails after setting it.
        if config.max_buffer_size != 2048 {
            context.set_latency_samples(config.max_buffer_size);
        }
        config.max_buffer_size != 1024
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

impl ClapPlugin for Probe {
    const CLAP_ID: &'static str = "test.latency";
    const CLAP_DESCRIPTION: Option<&'static str> = None;
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect];
}

#[derive(Default)]
struct Calls {
    changes: Cell<u32>,
    restarts: Cell<u32>,
}

unsafe extern "C" fn changed(host: *const clap_host) {
    let calls = &*((*host).host_data as *const Calls);
    calls.changes.set(calls.changes.get() + 1);
}

unsafe extern "C" fn restart(host: *const clap_host) {
    let calls = &*((*host).host_data as *const Calls);
    calls.restarts.set(calls.restarts.get() + 1);
}

unsafe extern "C" fn request_callback(_: *const clap_host) {}

unsafe extern "C" fn extension(_: *const clap_host, id: *const c_char) -> *const c_void {
    static LATENCY: clap_host_latency = clap_host_latency {
        changed: Some(changed),
    };
    if CStr::from_ptr(id) == CLAP_EXT_LATENCY {
        &LATENCY as *const _ as *const c_void
    } else {
        std::ptr::null()
    }
}

#[test]
fn latency_changes_only_during_activation() {
    let calls = Calls::default();
    let host = clap_host {
        clap_version: CLAP_VERSION,
        host_data: std::ptr::from_ref(&calls).cast_mut().cast(),
        name: c"Test".as_ptr(),
        vendor: c"Test".as_ptr(),
        url: c"".as_ptr(),
        version: c"1".as_ptr(),
        get_extension: Some(extension),
        request_restart: Some(restart),
        request_process: None,
        request_callback: Some(request_callback),
    };

    // SAFETY: The host outlives the wrapper. Only main-thread callbacks access the counters.
    unsafe {
        let wrapper = Wrapper::<Probe>::new(&host);
        let plugin = &*wrapper.clap_plugin.as_ptr();
        assert!(plugin.init.unwrap()(plugin));
        let ext = plugin.get_extension.unwrap()(plugin, CLAP_EXT_LATENCY.as_ptr());
        assert!(!ext.is_null());
        let get = (*ext.cast::<clap_plugin_latency>()).get.unwrap();
        let activate = |block| plugin.activate.unwrap()(plugin, 48000.0, 1, block);
        let deactivate = || plugin.deactivate.unwrap()(plugin);

        assert!(activate(64));
        assert_eq!(get(plugin), 64);
        assert_eq!(calls.changes.get(), 1);

        // An active plugin can be between processing runs, for example during a preset load.
        wrapper.set_latency_samples(128);
        assert_eq!(calls.restarts.get(), 1);
        assert_eq!(calls.changes.get(), 1);
        assert_eq!(get(plugin), 64);
        deactivate();

        // initialize() repeats the same request. The host still needs the new value.
        assert!(activate(128));
        assert_eq!(get(plugin), 128);
        assert_eq!(calls.changes.get(), 2);
        assert!(plugin.start_processing.unwrap()(plugin));
        wrapper.set_latency_samples(256);
        plugin.stop_processing.unwrap()(plugin);
        assert_eq!(calls.restarts.get(), 2);
        assert_eq!(get(plugin), 128);
        deactivate();

        wrapper.set_latency_samples(512);
        assert!(!activate(1024));
        assert_eq!(calls.changes.get(), 2);
        assert_eq!(calls.restarts.get(), 2);
        // A failed activation cannot replace the last valid request (512) with 1024.
        assert!(activate(2048));
        assert_eq!(get(plugin), 512);
        assert_eq!(calls.changes.get(), 3);
        deactivate();
        assert!(activate(512));
        assert_eq!(calls.changes.get(), 3);

        // The main thread handles this audio thread request after the host has deactivated.
        std::thread::scope(|scope| {
            scope.spawn(|| wrapper.set_latency_samples(64));
        });
        deactivate();
        plugin.on_main_thread.unwrap()(plugin);
        assert_eq!(calls.changes.get(), 3);
        assert_eq!(calls.restarts.get(), 2);
    }
}
