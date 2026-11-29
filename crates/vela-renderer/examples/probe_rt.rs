use pollster::FutureExt;

fn main() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapters = instance
        .enumerate_adapters(wgpu::Backends::VULKAN)
        .block_on();
    if let Some(adapter) = adapters.into_iter().next() {
        let info = adapter.get_info();
        let list = format!("{:?}", adapter.features());
        println!("adapter: {} ({:?})", info.name, info.device_type);
        for name in ["RAY_TRACING", "ACCELERATION", "RAY_QUERY", "RAY_HIT"] {
            let found: Vec<&str> = list.split(" | ").filter(|f| f.contains(name)).collect();
            println!("{name}: {found:?}");
        }
        println!(
            "max_acceleration_structures_per_shader_stage: {}",
            adapter
                .limits()
                .max_acceleration_structures_per_shader_stage
        );
    }
}
