//! What the shaders' functions work out, run on the GPU by a kernel put after their module and compared with values
//! worked out by hand. Without a wgpu adapter, a test says so and passes.

use isard_graphic_engine::shaders::Shader;
use isard_rhi::wgpu::device::Device;
use std::fmt::Write;
use std::task::{Context, Poll, Waker};

/// A uniform buffer a function reads: its binding, its numbers
type Uniform<'a> = ((u32, u32), &'a [f32]);

/// The numbers `expressions` have in the module of `shader`, its uniforms given; None without an adapter
fn values(shader: &Shader<'_>, uniforms: &[Uniform<'_>], expressions: &[&str]) -> Option<Vec<f32>> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();

    descriptor.backends = wgpu::Backends::PRIMARY;

    let instance = wgpu::Instance::new(descriptor);
    let made = Device::new(&instance, None, (1, 1), (true, wgpu::Limits::default()), |error| {
        panic!("{error}")
    });
    // Natively the adapter and the device are there at once
    let Poll::Ready(made) = std::pin::pin!(made).poll(&mut Context::from_waker(Waker::noop())) else {
        unreachable!("a native device is not waited for");
    };
    let made = made.inspect_err(|error| eprintln!("no wgpu adapter: {error}")).ok()?;
    let (device, queue) = (&made.device, &made.queue);
    let kept = expressions
        .iter()
        .enumerate()
        .fold(String::new(), |mut kept, (k, expression)| {
            let _ = writeln!(kept, "  probed[{k}] = f32({expression});");

            kept
        });
    let source = format!(
        "{}\n@group(3) @binding(9) var<storage, read_write> probed: array<f32>;\n\
         @compute @workgroup_size(1) fn probe() {{\n{kept}}}\n",
        shader.source()
    );
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(shader.label()),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("probe"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let buffer = |size: usize, usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size as u64,
            usage,
            mapped_at_creation: false,
        })
    };
    let probed = buffer(
        expressions.len() * 4,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    );
    let read = buffer(
        expressions.len() * 4,
        wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
    );
    let mut bound = vec![((3, 9), probed.clone())];

    for &(at, numbers) in uniforms {
        let uniform = buffer(
            numbers.len() * 4,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );

        queue.write_buffer(&uniform, 0, bytemuck::cast_slice(numbers));
        bound.push((at, uniform));
    }

    let mut commands = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let mut pass = commands.begin_compute_pass(&wgpu::ComputePassDescriptor::default());

    pass.set_pipeline(&pipeline);
    for group in 0..4 {
        let entries: Vec<_> = bound
            .iter()
            .filter(|((of, _), _)| *of == group)
            .map(|((_, binding), buffer)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();

        pass.set_bind_group(
            group,
            &device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(group),
                entries: &entries,
            }),
            &[],
        );
    }
    pass.dispatch_workgroups(1, 1, 1);
    drop(pass);
    commands.copy_buffer_to_buffer(&probed, 0, &read, 0, (expressions.len() * 4) as u64);
    queue.submit([commands.finish()]);
    read.map_async(wgpu::MapMode::Read, .., |mapped| mapped.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();

    let bytes = read.get_mapped_range(..).unwrap();

    Some(bytemuck::pod_collect_to_vec(&bytes[..]))
}

fn assert_near(found: &[f32], expected: &[f32]) {
    assert_eq!(found.len(), expected.len());
    for (k, (a, b)) in found.iter().zip(expected).enumerate() {
        assert!((a - b).abs() < 1e-3, "value {k}: {a}, not {b}");
    }
}

#[test]
fn a_labels_distance_through_parallel_rays_is_linear_between_the_near_and_far_planes() {
    // Near at 1, far at 101; parallel rays, then the perspective, whose depth is far (d − near) / (d (far − near))
    let symbols = |parallel| [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, parallel, 1.0, 101.0, 1.0, 1.0];

    if let Some(found) = values(
        &Shader::Symbols,
        &[((2, 0), &symbols(1.0))],
        &["distance_along(vec4<f32>(0.0, 0.0, 0.25, 1.0))", "distance_of(0.25)"],
    ) {
        assert_near(&found, &[26.0, 26.0]);
    }
    if let Some(found) = values(
        &Shader::Symbols,
        &[((2, 0), &symbols(0.0))],
        &[
            "distance_of(101.0 * 9.0 / (10.0 * 100.0))",
            "distance_along(vec4<f32>(0.0, 0.0, 9.0, 10.0))",
        ],
    ) {
        assert_near(&found, &[10.0, 10.0]);
    }
}

#[test]
fn a_feature_past_24_bits_is_drawn_as_nothing_in_the_picking_pass() {
    let mut view = [0.0; 108];

    // The layer's ordinal: 1
    view[34] = 1.0;

    let Some(found) = values(
        &Shader::Points,
        &[((0, 0), &view)],
        &[
            "pick_color(0xfffffeu).b * 255.0",
            "pick_color(0xfffffeu).a * 255.0",
            "pick_color(0xffffffu).a * 255.0",
            "pick_color(0x1000005u).r * 255.0",
            "pick_color(0x1000005u).a * 255.0",
        ],
    ) else {
        return;
    };

    assert_near(&found, &[255.0, 1.0, 0.0, 0.0, 0.0]);
}

#[test]
fn a_piece_passing_behind_the_eye_is_cut_a_thousandth_of_its_depth_in_front_of_it() {
    let Some(found) = values(
        &Shader::Flow,
        &[],
        &[
            // Wholly in front
            "eye_span(5.0, 1000.0).x",
            "eye_span(5.0, 1000.0).y",
            // From 1000 in front to 10 behind: at the depth 1, 999 of the 1010 along
            "eye_span(1000.0, -10.0).x",
            "eye_span(1000.0, -10.0).y",
            "eye_span(-10.0, 1000.0).x",
            "eye_span(-10.0, 1000.0).y",
            // Wholly behind: nothing
            "select(0.0, 1.0, eye_span(-1.0, -10.0).x > eye_span(-1.0, -10.0).y)",
            // Cut halfway, the depth found there twice as far down as the margin: cut a quarter along
            "eye_span_settled(vec2<f32>(0.0, 0.5), 1000.0, -10.0, -998.0).y",
        ],
    ) else {
        return;
    };

    assert_near(&found, &[0.0, 1.0, 0.0, 999.0 / 1010.0, 11.0 / 1010.0, 1.0, 1.0, 0.25]);
}

#[test]
fn the_sky_is_looked_at_in_twelve_directions_30_degrees_apart() {
    let read: Vec<String> = (0..12)
        .flat_map(|k| [format!("sky_direction({k}).x"), format!("sky_direction({k}).y")])
        .collect();
    let read: Vec<&str> = read.iter().map(String::as_str).collect();
    let Some(found) = values(&Shader::Scene, &[], &read) else {
        return;
    };
    let mut angles: Vec<f32> = found
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[x, y]| y.atan2(*x).to_degrees().rem_euclid(360.0))
        .map(|angle| if angle > 359.0 { 0.0 } else { angle })
        .collect();
    // Half of them near, spread all round as the others
    let near: f32 = found[..12].iter().sum();

    angles.sort_by(f32::total_cmp);
    for (k, angle) in angles.iter().enumerate() {
        assert!((angle - 30.0 * k as f32).abs() < 0.1, "{angles:?}");
    }
    assert!(near.abs() < 1e-3, "the near directions lean to a side: {near}");
}

#[test]
fn a_depth_packed_in_a_color_is_read_back_and_an_empty_pixel_is_the_farthest() {
    let Some(found) = values(
        &Shader::Points,
        &[],
        &[
            "unpack_depth(isard_pack_depth(0.25)) * 1000.0",
            "unpack_depth(isard_pack_depth(1.0))",
            "unpack_depth(vec4<f32>(0.0, 0.0, 128.0 / 255.0, 1.0)) * 1000.0",
            "unpack_depth(vec4<f32>(0.0))",
        ],
    ) else {
        return;
    };

    assert_near(&found, &[250.0, 1.0, 500.0, 1.0]);
}
