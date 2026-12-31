//! What the shaders' functions work out, run on the GPU by a kernel put after their module and compared with values
//! worked out by hand. Without a wgpu adapter, a test says so and passes; in CI it fails.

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
    let made = made
        .inspect_err(|error| {
            // In CI a failure, where every test would pass without a value read
            assert!(std::env::var_os("CI").is_none(), "no wgpu adapter: {error}");
            eprintln!("skipped: no wgpu adapter ({error})");
        })
        .ok()?;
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

/// The view's uniforms with the numbers of `parts` put at their places
fn view_with(parts: &[(usize, &[f32])]) -> [f32; 108] {
    let mut view = [0.0; 108];

    for (at, numbers) in parts {
        view[*at..at + numbers.len()].copy_from_slice(numbers);
    }

    view
}

const EAST: usize = 20;
const NORTH: usize = 24;
const UP: usize = 28;
const BODY: usize = 32;
const PLANE: usize = 36;

#[test]
fn a_model_on_the_globe_is_as_large_at_every_latitude() {
    let radius = 6_378_137.0f32;
    // Centered at 60° north, 0° east, wholly the globe, 0.001 unit per metre of the sphere
    let (sin, cos) = (60f32.to_radians().sin(), 60f32.to_radians().cos());
    let view = view_with(&[
        (EAST, &[0.0, 1.0, 0.0, 1.0]),
        (NORTH, &[-sin, 0.0, cos, radius * 0.001]),
        (UP, &[cos, 0.0, sin, 2.0 * std::f32::consts::PI * radius * 0.001 * cos]),
        (BODY, &[2.0 * std::f32::consts::PI * radius, radius]),
    ]);
    let Some(found) = values(
        &Shader::Models,
        &[((0, 0), &view)],
        &[
            // On the equator, at the center and at the pole (cosine and sine of the latitude, then of the longitude)
            "length(enu_at(vec4<f32>(1.0, 0.0, 1.0, 0.0), vec2<f32>(0.0))[2]) * 1000.0",
            "length(enu_at(vec4<f32>(0.5, 0.8660254, 1.0, 0.0), vec2<f32>(0.0))[0]) * 1000.0",
            "length(enu_at(vec4<f32>(0.0, 1.0, 1.0, 0.0), vec2<f32>(0.0))[1]) * 1000.0",
        ],
    ) else {
        return;
    };

    assert_near(&found, &[1.0, 1.0, 1.0]);
}

#[test]
fn a_model_on_a_polar_plane_is_stretched_as_the_ground_under_it() {
    // A polar stereographic plane of a sphere, true at the pole: ρ = 2 R tan(45° − φ/2), its scale 2 / (1 + sin φ)
    // (Snyder, 1987, 21-33 and 21-32 with k0 = 1). Centered at 60° north, a unit a metre
    let radius = 6_378_137.0f32;
    let rho = 2.0 * radius * 15f32.to_radians().tan();
    let view = view_with(&[
        (UP, &[0.0, 0.0, 1.0, 1.0]),
        (BODY, &[2.0 * std::f32::consts::PI * radius, radius]),
        (PLANE, &[1.0, rho, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0]),
    ]);
    let Some(found) = values(
        &Shader::Models,
        &[((0, 0), &view)],
        &[
            "length(enu_at(vec4<f32>(0.5, 0.8660254, 1.0, 0.0), vec2<f32>(0.0))[0])",
            // 30° north: the isometric latitude goes from 1.3169579 to 0.5493061
            "length(enu_at(vec4<f32>(0.8660254, 0.5, 1.0, 0.0), vec2<f32>(0.0, 0.7676518 / 6.2831853))[1])",
            // The up is the plane's
            "length(enu_at(vec4<f32>(0.8660254, 0.5, 1.0, 0.0), vec2<f32>(0.0, 0.7676518 / 6.2831853))[2])",
        ],
    ) else {
        return;
    };

    assert_near(&found, &[2.0 / 1.866_025_4, 4.0 / 3.0, 1.0]);
}

#[test]
fn a_transverse_series_gives_its_value_and_its_slope() {
    // w(δ) = a₁ δ + a₂ δ² + … + a₅ δ⁵, δ = 0.1 + 0.2 i (no eccentricity): worked out by hand in complex numbers for
    // a₁ = 1, a₂ = i, a₃ = 2, a₄ = 0, a₅ = 1. δ² = −0.03 + 0.04 i, δ³ = −0.011 − 0.002 i, δ⁴ = −0.0007 − 0.0024 i,
    // δ⁵ = 0.00041 − 0.00038 i: w = 0.1 − 0.04 − 0.022 + 0.00041 + i (0.2 − 0.03 − 0.004 − 0.00038)
    let view = view_with(&[(
        PLANE,
        &[1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 2.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0, 0.0],
    )]);
    let at = "vec2<f32>(0.2 / 6.2831853, -0.1 / 6.2831853), 0.0";
    let Some(found) = values(
        &Shader::Models,
        &[((0, 0), &view)],
        // East, then south; w' = 1 + 2 i δ + 6 δ² + 5 δ⁴
        &[
            &format!("isard_series_offset({at}).x"),
            &format!("isard_series_offset({at}).y"),
            &format!("isard_series_slope({at}).x"),
            &format!("isard_series_slope({at}).y"),
        ],
    ) else {
        return;
    };

    assert_near(&found, &[0.165_62, -0.038_41, 0.4165, 0.428]);
}

#[test]
fn only_round_caps_lengthen_the_dashes_of_a_style_line() {
    // MapLibre (`draw_line.ts`, `line_atlas.ts`): dashes are round or cut square at their length, `line-cap: square`
    // lengthening the ends of the line alone. A round one goes half a width past its end, in the middle of the line
    let Some(found) = values(
        &Shader::VectorLines,
        &[],
        &[
            "dash_reach(0, 0.0)",
            "dash_reach(2, 0.0)",
            "dash_reach(1, 0.0)",
            "dash_reach(1, 0.5)",
        ],
    ) else {
        return;
    };

    assert_near(&found, &[0.0, 0.0, 0.5, 0.0]);
}

#[test]
fn a_position_keeps_the_low_part_of_the_camera_s_offset_at_zoom_22() {
    // The world 2^31 pixels wide, the camera 2^-30 of it past the layer's offset: 2 pixels, lost if a compiler adds
    // the two parts of the camera's offset first (0.5 + 2^-30 is 0.5 in f32)
    const UP: usize = 28;
    let view = view_with(&[(UP, &[0.0, 0.0, 1.0, 2_147_483_648.0])]);
    let mut anchor = [0.0; 32];

    // Its `camera_hi`, its `camera_lo`
    anchor[2..6].copy_from_slice(&[0.5, 0.5, 2f32.powi(-30), 0.0]);

    let Some(found) = values(
        &Shader::VectorLines,
        &[((0, 0), &view), ((1, 0), &anchor)],
        &["plane_of(vec2<f32>(0.5)).x", "plane_of(vec2<f32>(0.5)).y"],
    ) else {
        return;
    };

    assert_near(&found, &[-2.0, 0.0]);
}

#[test]
fn a_wall_faces_one_direction_whatever_the_rounding_of_its_pixels_normals() {
    // Two normals 6e-4 radians apart, as two pixels of a wall have them seen close
    let Some(found) = values(
        &Shader::Tiles3d { projected: false },
        &[],
        &[
            "wall_direction(vec3<f32>(0.8, 0.6, 0.0)).x",
            "wall_direction(vec3<f32>(0.8, 0.6, 0.0)).y",
            "500.0 * distance(wall_direction(vec3<f32>(0.8, 0.6, 0.0)), wall_direction(vec3<f32>(0.79964, 0.60048, 0.0)))",
        ],
    ) else {
        return;
    };

    assert_near(&found, &[0.8, 0.6, 0.0]);
}
