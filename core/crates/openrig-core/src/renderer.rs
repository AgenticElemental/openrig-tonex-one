//! Desktop GPU renderer selection for OpenRig (`openrig-core`).
//!
//! On Windows and macOS, OpenRig prefers native modern presentation via `wgpu`
//! (DirectX 12 on Windows, Metal on macOS) to avoid legacy OpenGL (`glow`) DWM
//! compositor stalls and Apple's deprecated OpenGL layer, while preserving an
//! automatic pre-flight fallback to `glow` if no hardware `wgpu` adapter is
//! available (old pre-DX12 GPUs, broken drivers, or stripped VMs).
//!
//! Linux and Android continue compiling `glow` only (zero `wgpu` dependency).
//!
//! Environment overrides:
//! - `OPENRIG_RENDERER=glow` — force OpenGL (`glow`), skipping `wgpu` entirely.
//! - `OPENRIG_RENDERER=wgpu` — force `wgpu` (allowing software fallback such as
//!   Microsoft WARP if no hardware adapter is present).
//! - `OPENRIG_RENDERER=warp` — force `wgpu` software rasterizer (Microsoft Basic
//!   Render Driver on Windows DX12; avoids GPU driver/TDR interaction completely).
//! - `OPENRIG_RENDERER=auto` (or unset) — probe hardware `wgpu`, fall back to `glow`.
//! - Standard `WGPU_BACKEND` and `WGPU_POWER_PREF` variables are honored when set.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererChoice {
    Auto,
    Wgpu,
    Warp,
    Glow,
}

pub fn parse_renderer_override(raw: Option<&str>) -> RendererChoice {
    let Some(val) = raw else {
        return RendererChoice::Auto;
    };
    match val.trim().to_ascii_lowercase().as_str() {
        "glow" | "gl" | "opengl" => RendererChoice::Glow,
        "warp" | "software" | "cpu" => RendererChoice::Warp,
        "wgpu" | "dx12" | "d3d12" | "metal" => RendererChoice::Wgpu,
        _ => RendererChoice::Auto,
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod native_wgpu {
    use std::sync::Arc;

    use eframe::egui_wgpu::{self, wgpu};

    use super::RendererChoice;

    pub fn native_backends() -> wgpu::Backends {
        #[cfg(target_os = "windows")]
        {
            wgpu::Backends::DX12
        }
        #[cfg(target_os = "macos")]
        {
            wgpu::Backends::METAL
        }
    }

    pub fn resolve_backends() -> wgpu::Backends {
        wgpu::Backends::from_env().unwrap_or_else(native_backends)
    }

    pub fn resolve_power_preference() -> wgpu::PowerPreference {
        // Default to LowPower so hybrid Intel+NVIDIA / AMD laptops stay on their
        // integrated GPU instead of waking up the discrete GPU for a 2D pedal UI.
        wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower)
    }

    pub fn adapter_priority(
        device_type: wgpu::DeviceType,
        pref: wgpu::PowerPreference,
    ) -> u8 {
        match pref {
            wgpu::PowerPreference::HighPerformance => match device_type {
                wgpu::DeviceType::DiscreteGpu => 0,
                wgpu::DeviceType::IntegratedGpu => 1,
                wgpu::DeviceType::VirtualGpu => 2,
                wgpu::DeviceType::Other => 3,
                wgpu::DeviceType::Cpu => 4,
            },
            wgpu::PowerPreference::LowPower | wgpu::PowerPreference::None => match device_type {
                wgpu::DeviceType::IntegratedGpu => 0,
                wgpu::DeviceType::DiscreteGpu => 1,
                wgpu::DeviceType::VirtualGpu => 2,
                wgpu::DeviceType::Other => 3,
                wgpu::DeviceType::Cpu => 4,
            },
        }
    }

    fn instance_descriptor(backends: wgpu::Backends) -> wgpu::InstanceDescriptor {
        wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::from_build_config().with_env(),
            backend_options: wgpu::BackendOptions::from_env_or_default(),
        }
    }

    /// Probes available `wgpu` adapters before `eframe::run_native` creates the
    /// `winit` event loop. Returns the preferred non-CPU hardware adapter info,
    /// or `None` if only software/no adapters are present.
    fn probe_hardware_adapter(
        backends: wgpu::Backends,
        pref: wgpu::PowerPreference,
    ) -> Option<wgpu::AdapterInfo> {
        let instance = wgpu::Instance::new(&instance_descriptor(backends));
        instance
            .enumerate_adapters(backends)
            .into_iter()
            .map(|a| a.get_info())
            .filter(|info| info.device_type != wgpu::DeviceType::Cpu)
            .min_by_key(|info| adapter_priority(info.device_type, pref))
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum AdapterFilter {
        HardwareOnly,
        Any,
        CpuOnly,
    }

    fn build_wgpu_configuration(
        backends: wgpu::Backends,
        pref: wgpu::PowerPreference,
        filter: AdapterFilter,
    ) -> egui_wgpu::WgpuConfiguration {
        let selector: egui_wgpu::NativeAdapterSelectorMethod =
            Arc::new(move |adapters, surface| {
                let mut candidates: Vec<&wgpu::Adapter> = adapters
                    .iter()
                    .filter(|a| {
                        let surface_ok = surface.is_none_or(|s| a.is_surface_supported(s));
                        let type_ok = match filter {
                            AdapterFilter::HardwareOnly => {
                                a.get_info().device_type != wgpu::DeviceType::Cpu
                            }
                            AdapterFilter::Any => true,
                            AdapterFilter::CpuOnly => {
                                a.get_info().device_type == wgpu::DeviceType::Cpu
                            }
                        };
                        surface_ok && type_ok
                    })
                    .collect();
                candidates.sort_by_key(|a| adapter_priority(a.get_info().device_type, pref));
                candidates
                    .first()
                    .map(|a| (*a).clone())
                    .ok_or_else(|| {
                        format!(
                            "No compatible wgpu adapter found for backends {backends:?} (filter {filter:?}, checked {} adapters)",
                            adapters.len()
                        )
                    })
            });

        let device_descriptor: Arc<
            dyn Fn(&wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> + Send + Sync,
        > = Arc::new(|adapter| {
            let mut limits = if adapter.get_info().backend == wgpu::Backend::Gl {
                wgpu::Limits::downlevel_webgl2_defaults()
            } else {
                wgpu::Limits::default()
            };
            let adapter_max_2d = adapter.limits().max_texture_dimension_2d;
            if adapter_max_2d > 0 {
                limits.max_texture_dimension_2d = adapter_max_2d.min(8192);
            }
            wgpu::DeviceDescriptor {
                label: Some("openrig wgpu device"),
                required_features: wgpu::Features::default(),
                required_limits: limits,
                // Use MemoryUsage so DX12 gpu-allocator reserves compact 8 MB / 4 MB blocks
                // instead of Performance's ~395 MB upfront VRAM heaps for a 2D pedal UI.
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            }
        });

        let setup = egui_wgpu::WgpuSetupCreateNew {
            instance_descriptor: instance_descriptor(backends),
            power_preference: pref,
            native_adapter_selector: Some(selector),
            device_descriptor,
            ..Default::default()
        };

        egui_wgpu::WgpuConfiguration {
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: Some(2),
            wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
            on_surface_error: Arc::new(|err| match err {
                wgpu::SurfaceError::Lost => {
                    eprintln!("[openrig] wgpu surface lost; recreating swapchain");
                    egui_wgpu::SurfaceErrorAction::RecreateSurface
                }
                wgpu::SurfaceError::Outdated => egui_wgpu::SurfaceErrorAction::SkipFrame,
                other => {
                    eprintln!("[openrig] wgpu surface error: {other}; skipping frame");
                    egui_wgpu::SurfaceErrorAction::SkipFrame
                }
            }),
        }
    }

    pub fn configure(options: &mut eframe::NativeOptions, choice: RendererChoice) {
        match choice {
            RendererChoice::Glow => {
                options.renderer = eframe::Renderer::Glow;
            }
            RendererChoice::Warp => {
                let backends = resolve_backends();
                let pref = resolve_power_preference();
                options.renderer = eframe::Renderer::Wgpu;
                options.wgpu_options =
                    build_wgpu_configuration(backends, pref, AdapterFilter::CpuOnly);
            }
            RendererChoice::Wgpu => {
                let backends = resolve_backends();
                let pref = resolve_power_preference();
                options.renderer = eframe::Renderer::Wgpu;
                options.wgpu_options = build_wgpu_configuration(backends, pref, AdapterFilter::Any);
            }
            RendererChoice::Auto => {
                let backends = resolve_backends();
                let pref = resolve_power_preference();
                if probe_hardware_adapter(backends, pref).is_some() {
                    options.renderer = eframe::Renderer::Wgpu;
                    options.wgpu_options =
                        build_wgpu_configuration(backends, pref, AdapterFilter::HardwareOnly);
                } else {
                    options.renderer = eframe::Renderer::Glow;
                }
            }
        }
    }
}

/// Applies OpenRig's desktop renderer policy to `eframe::NativeOptions` before
/// `eframe::run_native` creates the `winit` event loop.
pub fn configure_native_options(options: &mut eframe::NativeOptions) {
    let raw = std::env::var("OPENRIG_RENDERER").ok();
    let choice = parse_renderer_override(raw.as_deref());
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        native_wgpu::configure(options, choice);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (options, choice);
    }
}

/// Human-readable description of the active renderer and GPU adapter once the
/// window has been created (e.g. `"DX12 (NVIDIA GeForce RTX 5090)"` or
/// `"OpenGL (glow)"`).
pub fn active_renderer_label(cc: &eframe::CreationContext<'_>) -> String {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    if let Some(rs) = &cc.wgpu_render_state {
        let info = rs.adapter.get_info();
        let backend = match info.backend {
            eframe::egui_wgpu::wgpu::Backend::Dx12 => "DX12",
            eframe::egui_wgpu::wgpu::Backend::Metal => "Metal",
            eframe::egui_wgpu::wgpu::Backend::Vulkan => "Vulkan",
            eframe::egui_wgpu::wgpu::Backend::Gl => "GL (wgpu)",
            eframe::egui_wgpu::wgpu::Backend::BrowserWebGpu => "WebGPU",
            eframe::egui_wgpu::wgpu::Backend::Empty => "Empty",
        };
        if info.name.is_empty() {
            return backend.to_string();
        }
        return format!("{backend} ({})", info.name);
    }
    let _ = cc;
    "OpenGL (glow)".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_renderer_override_variants() {
        assert_eq!(parse_renderer_override(None), RendererChoice::Auto);
        assert_eq!(parse_renderer_override(Some("")), RendererChoice::Auto);
        assert_eq!(parse_renderer_override(Some("auto")), RendererChoice::Auto);
        assert_eq!(parse_renderer_override(Some("unknown")), RendererChoice::Auto);
        assert_eq!(parse_renderer_override(Some("glow")), RendererChoice::Glow);
        assert_eq!(parse_renderer_override(Some(" GL ")), RendererChoice::Glow);
        assert_eq!(parse_renderer_override(Some("OpenGL")), RendererChoice::Glow);
        assert_eq!(parse_renderer_override(Some("wgpu")), RendererChoice::Wgpu);
        assert_eq!(parse_renderer_override(Some("DX12")), RendererChoice::Wgpu);
        assert_eq!(parse_renderer_override(Some("metal")), RendererChoice::Wgpu);
        assert_eq!(parse_renderer_override(Some("warp")), RendererChoice::Warp);
        assert_eq!(parse_renderer_override(Some("software")), RendererChoice::Warp);
        assert_eq!(parse_renderer_override(Some("CPU")), RendererChoice::Warp);
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[test]
    fn adapter_priority_prefers_igpu_for_low_power_and_dgpu_for_high_perf() {
        use eframe::egui_wgpu::wgpu::{DeviceType, PowerPreference};

        assert!(
            native_wgpu::adapter_priority(DeviceType::IntegratedGpu, PowerPreference::LowPower)
                < native_wgpu::adapter_priority(DeviceType::DiscreteGpu, PowerPreference::LowPower)
        );
        assert!(
            native_wgpu::adapter_priority(
                DeviceType::DiscreteGpu,
                PowerPreference::HighPerformance
            ) < native_wgpu::adapter_priority(
                DeviceType::IntegratedGpu,
                PowerPreference::HighPerformance
            )
        );
        assert!(
            native_wgpu::adapter_priority(DeviceType::DiscreteGpu, PowerPreference::LowPower)
                < native_wgpu::adapter_priority(DeviceType::Cpu, PowerPreference::LowPower)
        );
    }
}
