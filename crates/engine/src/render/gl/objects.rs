//! The GL objects: programs compiled and linked, the objects a constructor creates (deleted together on a failure),
//! the depth target of the passes over the screen, and a program's uniforms and samplers

use glow::HasContext;

/// Compiles and links a program; the error carries the info log. Nothing is left behind on a failure
pub fn program(gl: &glow::Context, vertex: &str, fragment: &str) -> Result<glow::Program, String> {
    // SAFETY: plain GL calls on a live context, every object created here is attached and deleted, or deleted on
    // the way out of an error
    unsafe {
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        let mut error = None;

        for (kind, source) in [(glow::VERTEX_SHADER, vertex), (glow::FRAGMENT_SHADER, fragment)] {
            let shader = match gl.create_shader(kind) {
                Ok(shader) => shader,
                Err(e) => {
                    error = Some(e);
                    break;
                }
            };

            shaders.push(shader);
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                error = Some(gl.get_shader_info_log(shader));
                break;
            }
            gl.attach_shader(program, shader);
        }
        if error.is_none() {
            gl.link_program(program);

            if !gl.get_program_link_status(program) {
                error = Some(gl.get_program_info_log(program));
            }
        }
        for shader in shaders {
            // Detaching a shader never attached is a harmless GL error
            if error.is_none() {
                gl.detach_shader(program, shader);
            }
            gl.delete_shader(shader);
        }

        match error {
            Some(e) => {
                gl.delete_program(program);

                Err(e)
            }
            None => Ok(program),
        }
    }
}

/// The GL objects a constructor creates, deleted together when it fails half-way (an early `?`): no leak on a partial
/// failure. `keep` hands them over once everything succeeded
pub struct Objects<'a> {
    gl: &'a glow::Context,
    programs: Vec<glow::Program>,
    vertex_arrays: Vec<glow::VertexArray>,
    buffers: Vec<glow::Buffer>,
    textures: Vec<glow::Texture>,
    framebuffers: Vec<glow::Framebuffer>,
    renderbuffers: Vec<glow::Renderbuffer>,
}

impl<'a> Objects<'a> {
    /// An empty set on `gl`: what is created through it is deleted on drop, unless `keep` is called
    pub fn new(gl: &'a glow::Context) -> Self {
        Self {
            gl,
            programs: Vec::new(),
            vertex_arrays: Vec::new(),
            buffers: Vec::new(),
            textures: Vec::new(),
            framebuffers: Vec::new(),
            renderbuffers: Vec::new(),
        }
    }

    /// Compiles and links a program (`program`), tracked for deletion
    pub fn program(&mut self, vertex: &str, fragment: &str) -> Result<glow::Program, String> {
        let program = program(self.gl, vertex, fragment)?;

        self.programs.push(program);

        Ok(program)
    }

    /// Creates a vertex array, tracked for deletion
    pub fn vertex_array(&mut self) -> Result<glow::VertexArray, String> {
        // SAFETY: creation on a live context, tracked for deletion
        let vao = unsafe { self.gl.create_vertex_array()? };

        self.vertex_arrays.push(vao);

        Ok(vao)
    }

    /// Creates a buffer, tracked for deletion
    pub fn buffer(&mut self) -> Result<glow::Buffer, String> {
        // SAFETY: creation on a live context, tracked for deletion
        let buffer = unsafe { self.gl.create_buffer()? };

        self.buffers.push(buffer);

        Ok(buffer)
    }

    /// Creates a texture, tracked for deletion
    pub fn texture(&mut self) -> Result<glow::Texture, String> {
        // SAFETY: creation on a live context, tracked for deletion
        let texture = unsafe { self.gl.create_texture()? };

        self.textures.push(texture);

        Ok(texture)
    }

    /// A texture already made (`table_texture`…), deleted with the others on a failure
    pub fn adopt_texture(&mut self, texture: glow::Texture) -> glow::Texture {
        self.textures.push(texture);

        texture
    }

    /// Creates a framebuffer, tracked for deletion
    pub fn framebuffer(&mut self) -> Result<glow::Framebuffer, String> {
        // SAFETY: creation on a live context, tracked for deletion
        let framebuffer = unsafe { self.gl.create_framebuffer()? };

        self.framebuffers.push(framebuffer);

        Ok(framebuffer)
    }

    /// Creates a renderbuffer, tracked for deletion
    pub fn renderbuffer(&mut self) -> Result<glow::Renderbuffer, String> {
        // SAFETY: creation on a live context, tracked for deletion
        let renderbuffer = unsafe { self.gl.create_renderbuffer()? };

        self.renderbuffers.push(renderbuffer);

        Ok(renderbuffer)
    }

    /// Everything succeeded: the objects belong to the caller from now on
    pub fn keep(mut self) {
        self.programs.clear();
        self.vertex_arrays.clear();
        self.buffers.clear();
        self.textures.clear();
        self.framebuffers.clear();
        self.renderbuffers.clear();
    }
}

/// A depth (and stencil) texture the size of the canvas and its framebuffer, made again when the canvas changes size:
/// the scene's depth drawn again for a pass over the screen (the viewshed, panoramas, the surface under a point)
#[derive(Default)]
pub struct DepthTarget(Option<(glow::Texture, glow::Framebuffer, (i32, i32))>);

impl DepthTarget {
    /// The framebuffer and its texture at `size`, made (or made again) if needed
    pub fn at(&mut self, gl: &glow::Context, size: (i32, i32)) -> Result<(glow::Framebuffer, glow::Texture), String> {
        if let Some((texture, framebuffer, at)) = self.0
            && at == size
        {
            return Ok((framebuffer, texture));
        }
        self.delete(gl);

        let mut objects = Objects::new(gl);
        let texture = objects.texture()?;
        let framebuffer = objects.framebuffer()?;

        objects.keep();
        // SAFETY: storage and attachment of objects just created on the live context
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::DEPTH24_STENCIL8, size.0, size.1);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::DEPTH_STENCIL_ATTACHMENT,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        self.0 = Some((texture, framebuffer, size));

        Ok((framebuffer, texture))
    }

    /// Its texture, if made
    pub fn texture(&self) -> Option<glow::Texture> {
        self.0.map(|(texture, ..)| texture)
    }

    /// Deletes the texture and framebuffer if made; the target can be used again (made anew on the next `target`)
    pub fn delete(&mut self, gl: &glow::Context) {
        if let Some((texture, framebuffer, _)) = self.0.take() {
            // SAFETY: objects owned by the target, not used afterwards
            unsafe {
                gl.delete_texture(texture);
                gl.delete_framebuffer(framebuffer);
            }
        }
    }
}

impl Drop for Objects<'_> {
    fn drop(&mut self) {
        let gl = self.gl;

        // SAFETY: objects created by this guard and never handed over (`keep` empties the lists)
        unsafe {
            for &p in &self.programs {
                gl.delete_program(p);
            }
            for &v in &self.vertex_arrays {
                gl.delete_vertex_array(v);
            }
            for &b in &self.buffers {
                gl.delete_buffer(b);
            }
            for &t in &self.textures {
                gl.delete_texture(t);
            }
            for &f in &self.framebuffers {
                gl.delete_framebuffer(f);
            }

            for &r in &self.renderbuffers {
                gl.delete_renderbuffer(r);
            }
        }
    }
}

/// A struct of a program's uniform locations, one field per uniform with its GLSL name, looked up once by `locate`:
/// read by name where they are set (`u.width`), not by their place in a list
macro_rules! uniform_struct {
    ($(#[$meta:meta])* $vis:vis struct $name:ident { $($(#[$field_meta:meta])* $field:ident: $glsl:literal),* $(,)? }) => {
        $(#[$meta])*
        $vis struct $name {
            $($(#[$field_meta])* pub $field: Option<glow::UniformLocation>,)*
        }

        impl $name {
            /// The GLSL names of the uniforms, in the order of the fields
            pub const NAMES: &[&str] = &[$($glsl),*];

            /// The locations in a linked program
            pub fn locate(gl: &glow::Context, program: glow::Program) -> Self {
                // The fields are evaluated in their order, as the names are listed
                let mut names = Self::NAMES.iter().copied();

                // SAFETY: lookups on a linked program
                unsafe {
                    Self {
                        $($field: glow::HasContext::get_uniform_location(gl, program, names.next().unwrap_or_default()),)*
                    }
                }
            }
        }
    };
}

pub(crate) use uniform_struct;

/// Uniform locations of a program, looked up once
pub fn uniforms<const N: usize>(
    gl: &glow::Context,
    program: glow::Program,
    names: [&str; N],
) -> [Option<glow::UniformLocation>; N] {
    // SAFETY: lookup on a linked program
    names.map(|name| unsafe { gl.get_uniform_location(program, name) })
}

/// Sets the texture units of samplers of a program, once after it is linked (they never change): the program is left
/// in use
pub fn sampler_units(gl: &glow::Context, program: glow::Program, units: &[(Option<&glow::UniformLocation>, u32)]) {
    // SAFETY: uniforms of a linked program, put in use
    unsafe {
        gl.use_program(Some(program));

        for &(location, unit) in units {
            gl.uniform_1_i32(location, unit as i32);
        }
    }
}
