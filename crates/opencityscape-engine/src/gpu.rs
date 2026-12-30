//! OpenGL renderer (via `glow`) with a real depth buffer: textured world batches plus animated
//! `.mdl` instances blended between animation steps in the vertex shader.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::glow::{self, HasContext};

use crate::assets::{frame_pair, frame_pair_in_clip, AnimClip};
use crate::math::{Frustum, Mat4, Vec3, IDENTITY};
use crate::vfs::normalize_key;
use crate::world::{LoadedWorld, ModelInstance};

const VERT_BODY: &str = r#"
uniform mat4 u_view_proj;
uniform mat4 u_model;
uniform float u_mix;
uniform vec2 u_uv_scale;
in vec3 a_pos;
in vec3 a_pos_next;
in vec2 a_uv;
out vec2 v_uv;
out vec3 v_world;
void main() {
    vec3 p = mix(a_pos, a_pos_next, u_mix);
    vec4 w = u_model * vec4(p, 1.0);
    v_world = w.xyz;
    v_uv = a_uv * u_uv_scale;
    gl_Position = u_view_proj * w;
}
"#;

const FRAG_BODY: &str = r#"
uniform sampler2D u_tex;
uniform vec3 u_eye;
uniform vec3 u_light_dir;
uniform vec3 u_fog_color;
uniform float u_fog_start;
uniform float u_fog_end;
in vec2 v_uv;
in vec3 v_world;
out vec4 o_color;
void main() {
    vec4 t = texture(u_tex, v_uv);
    if (t.a < 0.1) discard;
    vec3 n = normalize(cross(dFdx(v_world), dFdy(v_world)));
    if (dot(n, u_eye - v_world) < 0.0) n = -n;
    float diffuse = max(dot(n, normalize(-u_light_dir)), 0.0);
    vec3 lit = vec3(0.42) + vec3(0.62, 0.60, 0.55) * diffuse;
    vec3 color = t.rgb * lit;
    if (u_fog_end > u_fog_start) {
        float dist = length(v_world - u_eye);
        float fog = clamp((dist - u_fog_start) / (u_fog_end - u_fog_start), 0.0, 1.0);
        color = mix(color, u_fog_color, fog);
    }
    o_color = vec4(color, 1.0);
}
"#;

/// Normalized direction the sun shines toward.
const LIGHT_DIR: [f32; 3] = [-0.35, -0.85, -0.4];

struct GpuTexture {
    tex: glow::Texture,
    uv_scale: [f32; 2],
}

struct WorldBatch {
    vbo: glow::Buffer,
    vertex_count: i32,
    texture: Option<String>,
}

struct GpuModel {
    pos_vbo: glow::Buffer,
    uv_vbo: glow::Buffer,
    vertex_count: usize,
    steps: usize,
    secs_per_frame: f32,
    clips: Vec<AnimClip>,
}

struct Attribs {
    pos: u32,
    pos_next: u32,
    uv: u32,
}

#[derive(Default)]
struct Uniforms {
    view_proj: Option<glow::UniformLocation>,
    model: Option<glow::UniformLocation>,
    mix: Option<glow::UniformLocation>,
    uv_scale: Option<glow::UniformLocation>,
    tex: Option<glow::UniformLocation>,
    eye: Option<glow::UniformLocation>,
    light_dir: Option<glow::UniformLocation>,
    fog_color: Option<glow::UniformLocation>,
    fog_start: Option<glow::UniformLocation>,
    fog_end: Option<glow::UniformLocation>,
}

/// Dynamic animated model draw command (e.g. dinosaur actor parts).
#[derive(Debug, Clone)]
pub struct DynamicDraw {
    pub mesh: usize,
    pub texture: Option<String>,
    pub matrix: Mat4,
    pub world_center: Vec3,
    pub world_radius: f32,
    pub clip_index: usize,
    pub anim_time: f32,
    pub looping: bool,
}

/// First-person viewmodel draw command rendered with a cleared depth buffer and no fog.
#[derive(Debug, Clone)]
pub struct ViewmodelDraw {
    pub mesh: usize,
    pub texture: Option<String>,
    pub proj: Mat4,
    pub model: Mat4,
    pub clip_index: usize,
    pub anim_time: f32,
    pub looping: bool,
}

/// Per-frame draw statistics shown in the HUD.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStats {
    pub models_drawn: usize,
    pub models_total: usize,
    pub world_draw_calls: usize,
}

pub struct GpuRenderer {
    gl: Arc<glow::Context>,
    program: glow::Program,
    vao: glow::VertexArray,
    attribs: Attribs,
    uniforms: Uniforms,
    batches: Vec<WorldBatch>,
    models: Vec<GpuModel>,
    textures: HashMap<String, GpuTexture>,
    fallback: GpuTexture,
    instances: Vec<ModelInstance>,
    clear_color: [f32; 3],
    pub stats: FrameStats,
}

fn as_bytes(v: &[f32]) -> &[u8] {
    // SAFETY: `f32` has no padding or invalid bit patterns; the slice is only read as bytes.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

unsafe fn upload_buffer(gl: &glow::Context, data: &[f32]) -> Result<glow::Buffer, String> {
    let buf = gl.create_buffer()?;
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(buf));
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, as_bytes(data), glow::STATIC_DRAW);
    Ok(buf)
}

unsafe fn upload_texture(
    gl: &glow::Context,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<glow::Texture, String> {
    let tex = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::REPEAT as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MIN_FILTER,
        glow::LINEAR_MIPMAP_LINEAR as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MAG_FILTER,
        glow::LINEAR as i32,
    );
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        width as i32,
        height as i32,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        Some(rgba),
    );
    gl.generate_mipmap(glow::TEXTURE_2D);
    Ok(tex)
}

unsafe fn compile(gl: &glow::Context, kind: u32, src: &str) -> Result<glow::Shader, String> {
    let sh = gl.create_shader(kind)?;
    gl.shader_source(sh, src);
    gl.compile_shader(sh);
    if !gl.get_shader_compile_status(sh) {
        let log = gl.get_shader_info_log(sh);
        gl.delete_shader(sh);
        return Err(format!("shader compile failed: {log}"));
    }
    Ok(sh)
}

impl GpuRenderer {
    pub fn new(gl: Arc<glow::Context>, world: &LoadedWorld) -> Result<Self, String> {
        // SAFETY: all GL calls happen on the thread owning the current context provided by eframe.
        unsafe {
            let glsl = gl.get_parameter_string(glow::SHADING_LANGUAGE_VERSION);
            let header = if glsl.contains("ES") {
                "#version 300 es\nprecision highp float;\n"
            } else {
                "#version 150\n"
            };
            let vs = compile(&gl, glow::VERTEX_SHADER, &format!("{header}{VERT_BODY}"))?;
            let fs = compile(&gl, glow::FRAGMENT_SHADER, &format!("{header}{FRAG_BODY}"))?;
            let program = gl.create_program()?;
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(format!(
                    "program link failed: {}",
                    gl.get_program_info_log(program)
                ));
            }
            gl.delete_shader(vs);
            gl.delete_shader(fs);

            let attrib = |name: &str| {
                gl.get_attrib_location(program, name)
                    .ok_or_else(|| format!("missing vertex attribute {name}"))
            };
            let attribs = Attribs {
                pos: attrib("a_pos")?,
                pos_next: attrib("a_pos_next")?,
                uv: attrib("a_uv")?,
            };
            let u = |name: &str| gl.get_uniform_location(program, name);
            let uniforms = Uniforms {
                view_proj: u("u_view_proj"),
                model: u("u_model"),
                mix: u("u_mix"),
                uv_scale: u("u_uv_scale"),
                tex: u("u_tex"),
                eye: u("u_eye"),
                light_dir: u("u_light_dir"),
                fog_color: u("u_fog_color"),
                fog_start: u("u_fog_start"),
                fog_end: u("u_fog_end"),
            };
            let vao = gl.create_vertex_array()?;

            // Neutral grey fallback for missing/procedural textures.
            let grey = [168u8, 168, 168, 255].repeat(4);
            let fallback = GpuTexture {
                tex: upload_texture(&gl, 2, 2, &grey)?,
                uv_scale: [1.0, 1.0],
            };

            let mut textures = HashMap::new();
            for (key, img) in &world.textures {
                textures.insert(
                    key.clone(),
                    GpuTexture {
                        tex: upload_texture(&gl, img.width, img.height, &img.rgba)?,
                        uv_scale: img.uv_scale,
                    },
                );
            }

            let mut batches = Vec::new();
            for b in &world.scene.batches {
                let mut data = Vec::with_capacity(b.vertices.len() * 5);
                for v in &b.vertices {
                    data.extend_from_slice(&v.pos);
                    data.extend_from_slice(&v.uv);
                }
                batches.push(WorldBatch {
                    vbo: upload_buffer(&gl, &data)?,
                    vertex_count: b.vertices.len() as i32,
                    texture: b.texture.as_deref().map(normalize_key),
                });
            }

            let mut models = Vec::new();
            for m in &world.meshes {
                let mut pos = Vec::with_capacity(m.frames.len() * m.vertex_count() * 3);
                for frame in &m.frames {
                    for p in frame {
                        pos.extend_from_slice(p);
                    }
                }
                let uvs: Vec<f32> = m.uvs.iter().flat_map(|uv| [uv[0], uv[1]]).collect();
                models.push(GpuModel {
                    pos_vbo: upload_buffer(&gl, &pos)?,
                    uv_vbo: upload_buffer(&gl, &uvs)?,
                    vertex_count: m.vertex_count(),
                    steps: m.frames.len(),
                    secs_per_frame: m.secs_per_frame,
                    clips: m.clips.clone(),
                });
            }
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);

            let mut instances = world.instances.clone();
            instances.sort_by_key(|i| i.mesh);
            let stats = FrameStats {
                models_total: instances.len(),
                ..Default::default()
            };

            Ok(Self {
                gl,
                program,
                vao,
                attribs,
                uniforms,
                batches,
                models,
                textures,
                fallback,
                instances,
                clear_color: world.clear_color,
                stats,
            })
        }
    }

    unsafe fn bind_texture(&self, key: Option<&str>) -> [f32; 2] {
        let t = key
            .and_then(|k| self.textures.get(&normalize_key(k)))
            .unwrap_or(&self.fallback);
        self.gl.bind_texture(glow::TEXTURE_2D, Some(t.tex));
        t.uv_scale
    }

    /// Clears the depth buffer and draws the world, static and dynamic model instances, and an
    /// optional first-person viewmodel into the currently bound framebuffer/viewport.
    pub fn draw(
        &mut self,
        view_proj: &Mat4,
        eye: Vec3,
        time: f32,
        dynamic: &[DynamicDraw],
        viewmodel: Option<&ViewmodelDraw>,
    ) {
        let frustum = Frustum::from_view_proj(view_proj);
        let gl = &*self.gl;
        let a = &self.attribs;
        let un = &self.uniforms;
        let mut drawn = 0usize;
        let mut calls = 0usize;
        // SAFETY: GL context is current on the render thread inside the egui paint callback.
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::BLEND);

            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));
            gl.uniform_matrix_4_f32_slice(un.view_proj.as_ref(), false, view_proj);
            gl.uniform_3_f32(un.eye.as_ref(), eye[0], eye[1], eye[2]);
            gl.uniform_3_f32(
                un.light_dir.as_ref(),
                LIGHT_DIR[0],
                LIGHT_DIR[1],
                LIGHT_DIR[2],
            );
            gl.uniform_3_f32(
                un.fog_color.as_ref(),
                self.clear_color[0],
                self.clear_color[1],
                self.clear_color[2],
            );
            gl.uniform_1_f32(un.fog_start.as_ref(), 45.0);
            gl.uniform_1_f32(un.fog_end.as_ref(), 260.0);
            gl.uniform_1_i32(un.tex.as_ref(), 0);
            gl.active_texture(glow::TEXTURE0);
            gl.enable_vertex_attrib_array(a.pos);
            gl.enable_vertex_attrib_array(a.pos_next);
            gl.enable_vertex_attrib_array(a.uv);

            gl.uniform_matrix_4_f32_slice(un.model.as_ref(), false, &IDENTITY);
            gl.uniform_1_f32(un.mix.as_ref(), 0.0);
            for b in &self.batches {
                let s = self.bind_texture(b.texture.as_deref());
                gl.uniform_2_f32(un.uv_scale.as_ref(), s[0], s[1]);
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(b.vbo));
                gl.vertex_attrib_pointer_f32(a.pos, 3, glow::FLOAT, false, 20, 0);
                gl.vertex_attrib_pointer_f32(a.pos_next, 3, glow::FLOAT, false, 20, 0);
                gl.vertex_attrib_pointer_f32(a.uv, 2, glow::FLOAT, false, 20, 12);
                gl.draw_arrays(glow::TRIANGLES, 0, b.vertex_count);
                calls += 1;
            }

            for inst in &self.instances {
                if !frustum.sphere_visible(inst.world_center, inst.world_radius) {
                    continue;
                }
                let m = &self.models[inst.mesh];
                let (fa, fb, mix) = frame_pair(time + inst.phase, m.secs_per_frame, m.steps);
                let s = self.bind_texture(inst.texture.as_deref());
                let _ = s; // Model UVs are already normalized by the model mapping size.
                gl.uniform_2_f32(un.uv_scale.as_ref(), 1.0, 1.0);
                gl.uniform_matrix_4_f32_slice(un.model.as_ref(), false, &inst.matrix);
                gl.uniform_1_f32(un.mix.as_ref(), mix);
                let stride_frame = (m.vertex_count * 12) as i32;
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(m.pos_vbo));
                gl.vertex_attrib_pointer_f32(
                    a.pos,
                    3,
                    glow::FLOAT,
                    false,
                    12,
                    fa as i32 * stride_frame,
                );
                gl.vertex_attrib_pointer_f32(
                    a.pos_next,
                    3,
                    glow::FLOAT,
                    false,
                    12,
                    fb as i32 * stride_frame,
                );
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(m.uv_vbo));
                gl.vertex_attrib_pointer_f32(a.uv, 2, glow::FLOAT, false, 8, 0);
                gl.draw_arrays(glow::TRIANGLES, 0, m.vertex_count as i32);
                drawn += 1;
                calls += 1;
            }

            for d in dynamic {
                if !frustum.sphere_visible(d.world_center, d.world_radius) {
                    continue;
                }
                let Some(m) = self.models.get(d.mesh) else {
                    continue;
                };
                let (fa, fb, mix) = m
                    .clips
                    .get(d.clip_index)
                    .map(|clip| {
                        frame_pair_in_clip(
                            d.anim_time,
                            clip.secs_per_frame,
                            clip.start_step,
                            clip.step_count,
                            d.looping,
                        )
                    })
                    .unwrap_or((0, 0, 0.0));
                let _ = self.bind_texture(d.texture.as_deref());
                gl.uniform_2_f32(un.uv_scale.as_ref(), 1.0, 1.0);
                gl.uniform_matrix_4_f32_slice(un.model.as_ref(), false, &d.matrix);
                gl.uniform_1_f32(un.mix.as_ref(), mix);
                let stride_frame = (m.vertex_count * 12) as i32;
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(m.pos_vbo));
                gl.vertex_attrib_pointer_f32(
                    a.pos,
                    3,
                    glow::FLOAT,
                    false,
                    12,
                    fa as i32 * stride_frame,
                );
                gl.vertex_attrib_pointer_f32(
                    a.pos_next,
                    3,
                    glow::FLOAT,
                    false,
                    12,
                    fb as i32 * stride_frame,
                );
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(m.uv_vbo));
                gl.vertex_attrib_pointer_f32(a.uv, 2, glow::FLOAT, false, 8, 0);
                gl.draw_arrays(glow::TRIANGLES, 0, m.vertex_count as i32);
                drawn += 1;
                calls += 1;
            }

            if let Some(vm) = viewmodel {
                if let Some(m) = self.models.get(vm.mesh) {
                    gl.clear(glow::DEPTH_BUFFER_BIT);
                    gl.uniform_1_f32(un.fog_start.as_ref(), 0.0);
                    gl.uniform_1_f32(un.fog_end.as_ref(), 0.0);
                    gl.uniform_matrix_4_f32_slice(un.view_proj.as_ref(), false, &vm.proj);
                    gl.uniform_matrix_4_f32_slice(un.model.as_ref(), false, &vm.model);
                    gl.uniform_3_f32(un.eye.as_ref(), 0.0, 0.0, 0.0);
                    let (fa, fb, mix) = m
                        .clips
                        .get(vm.clip_index)
                        .map(|clip| {
                            frame_pair_in_clip(
                                vm.anim_time,
                                clip.secs_per_frame,
                                clip.start_step,
                                clip.step_count,
                                vm.looping,
                            )
                        })
                        .unwrap_or((0, 0, 0.0));
                    let _ = self.bind_texture(vm.texture.as_deref());
                    gl.uniform_2_f32(un.uv_scale.as_ref(), 1.0, 1.0);
                    gl.uniform_1_f32(un.mix.as_ref(), mix);
                    let stride_frame = (m.vertex_count * 12) as i32;
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(m.pos_vbo));
                    gl.vertex_attrib_pointer_f32(
                        a.pos,
                        3,
                        glow::FLOAT,
                        false,
                        12,
                        fa as i32 * stride_frame,
                    );
                    gl.vertex_attrib_pointer_f32(
                        a.pos_next,
                        3,
                        glow::FLOAT,
                        false,
                        12,
                        fb as i32 * stride_frame,
                    );
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(m.uv_vbo));
                    gl.vertex_attrib_pointer_f32(a.uv, 2, glow::FLOAT, false, 8, 0);
                    gl.draw_arrays(glow::TRIANGLES, 0, m.vertex_count as i32);
                    calls += 1;
                }
            }

            gl.disable_vertex_attrib_array(a.pos);
            gl.disable_vertex_attrib_array(a.pos_next);
            gl.disable_vertex_attrib_array(a.uv);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
            gl.disable(glow::DEPTH_TEST);
        }
        self.stats.models_drawn = drawn;
        self.stats.world_draw_calls = calls;
    }
}
