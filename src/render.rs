//! WebGL2: a shadow pass, then the lit bird over a transparent ground so the page shows through.

use crate::bird::{self, STRIDE};
use crate::math::*;
use crate::rig::*;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext as Gl, WebGlBuffer, WebGlFramebuffer, WebGlProgram, WebGlTexture, WebGlUniformLocation, WebGlVertexArrayObject};

const SKINNING: &str = r#"#version 300 es
precision highp float;
layout(location=0) in vec3 a_pos;
layout(location=1) in vec3 a_normal;
layout(location=2) in vec3 a_colour;
layout(location=3) in vec4 a_surface; // u, v, material, feather length
layout(location=4) in vec4 a_bones;
layout(location=5) in vec4 a_weights;
uniform vec4 u_bones[38 * 3];
uniform mat4 u_view_proj;
uniform mat4 u_light_proj;
uniform float u_fluff;
void skin(out vec3 p, out vec3 n) {
  vec4 rows[3] = vec4[3](vec4(0.), vec4(0.), vec4(0.));
  for (int i = 0; i < 4; i++) {
    int b = int(a_bones[i] + .5) * 3;
    for (int r = 0; r < 3; r++) rows[r] += u_bones[b + r] * a_weights[i];
  }
  vec3 rest = a_pos;
  if (a_surface.z < .5 && a_surface.w < .2) rest += a_normal * u_fluff * a_surface.y * a_surface.w * .35;
  vec4 q = vec4(rest, 1.);
  p = vec3(dot(rows[0], q), dot(rows[1], q), dot(rows[2], q));
  n = normalize(vec3(dot(rows[0].xyz, a_normal), dot(rows[1].xyz, a_normal), dot(rows[2].xyz, a_normal)));
}
"#;

const DEPTH_VS: &str = r#"
out vec3 v_surface;
void main() {
  vec3 p, n; skin(p, n);
  v_surface = a_surface.xyz;
  gl_Position = u_light_proj * vec4(p, 1.);
}"#;

const DEPTH_FS: &str = r#"#version 300 es
precision highp float;
in vec3 v_surface;
void main() {
  float u = v_surface.x, v = v_surface.y;
  if (v_surface.z < .5 && v > .5 && u * u + pow((v - .5) / .5, 2.) > 1.) discard;
}"#;

const MAIN_VS: &str = r#"
out vec3 v_pos; out vec3 v_normal; out vec3 v_colour; out vec3 v_rest; out vec4 v_surface; out vec4 v_shadow;
void main() {
  vec3 p, n; skin(p, n);
  v_pos = p; v_normal = n; v_colour = a_colour; v_rest = a_pos; v_surface = a_surface;
  v_shadow = u_light_proj * vec4(p + n * .006, 1.);
  gl_Position = u_view_proj * vec4(p, 1.);
}"#;

const MAIN_FS: &str = r#"#version 300 es
precision highp float;
precision highp sampler2DShadow;
in vec3 v_pos; in vec3 v_normal; in vec3 v_colour; in vec3 v_rest; in vec4 v_surface; in vec4 v_shadow;
uniform vec3 u_eye;
uniform vec3 u_key;
uniform vec3 u_ground;
uniform sampler2DShadow u_shadow;
out vec4 o;

float hash(vec3 p) { p = fract(p * .3183099 + .1); p *= 17.; return fract(p.x * p.y * p.z * (p.x + p.y + p.z)); }
float noise(vec3 x) {
  vec3 i = floor(x), f = fract(x); f = f * f * (3. - 2. * f);
  return mix(mix(mix(hash(i), hash(i + vec3(1,0,0)), f.x), mix(hash(i + vec3(0,1,0)), hash(i + vec3(1,1,0)), f.x), f.y),
             mix(mix(hash(i + vec3(0,0,1)), hash(i + vec3(1,0,1)), f.x), mix(hash(i + vec3(0,1,1)), hash(i + vec3(1,1,1)), f.x), f.y), f.z);
}
float shadow() {
  vec3 s = v_shadow.xyz / v_shadow.w * .5 + .5;
  if (any(lessThan(s, vec3(0.))) || any(greaterThan(s, vec3(1.)))) return 1.;
  float sum = 0.;
  for (int y = -TAPS; y <= TAPS; y++) for (int x = -TAPS; x <= TAPS; x++)
    sum += texture(u_shadow, vec3(s.xy + vec2(x, y) * 1.3 / SHADOW_SIZE, s.z - .0012));
  return sum / float((2 * TAPS + 1) * (2 * TAPS + 1));
}
float ggx(float nh, float r) { float a = r * r, d = nh * nh * (a * a - 1.) + 1.; return a * a / (3.1416 * d * d); }
vec3 sky(vec3 d, float blur) {
  vec3 c = mix(u_ground * .55, vec3(.95, .97, 1.), smoothstep(-.5 - blur, .5 + blur, d.y));
  // A window, for the eye and beak to reflect.
  vec3 w = normalize(vec3(-.45, .55, .75));
  vec3 x = normalize(cross(vec3(0, 1, 0), w)), y = cross(w, x);
  vec2 q = vec2(dot(d, x), dot(d, y)) / max(dot(d, w), .01);
  float pane = smoothstep(.34 + blur, .30 - blur, abs(q.x)) * smoothstep(.40 + blur, .36 - blur, abs(q.y)) * step(0., dot(d, w));
  return c * (1. - .7 * step(blur, .1)) + pane * mix(2.6, 14., step(blur, .1)) * (1. - blur);
}
vec3 aces(vec3 x) { return clamp(x * (2.51 * x + .03) / (x * (2.43 * x + .59) + .14), 0., 1.); }

void main() {
  vec3 N = normalize(v_normal), V = normalize(u_eye - v_pos), L = u_key;
  vec3 base = v_colour;
  int mat = int(v_surface.z + .5);
  float rough = .62, f0 = .035, wrap = .35, occ = 1.;
  if (mat == 0) {
    float u = v_surface.x, v = v_surface.y, len = v_surface.w;
    if (!gl_FrontFacing) { N = -N; base *= .72; }
    // Rounded tip with a slightly ragged edge.
    float fine = 26. + len * 190.;
    float barb = v * fine - abs(u) * (5. + 7. * len);
    float rag = noise(vec3(barb * 1.3, u * 3., v_rest.x * 40.)) * .22;
    float k = len < .2 ? .5 : .78;
    if (v > k && u * u + pow((v - k) / (1. - k), 2.) + rag * 1.6 > 1.08) discard;
    if (abs(u) + rag * .6 > 1.05) discard;
    float px = fwidth(barb);
    float keep = clamp(1.2 - px * 1.6, 0., 1.);
    float line = sin(barb * 6.2832) * keep;
    vec3 T = dFdx(v_pos) * dFdy(v_surface.x) - dFdy(v_pos) * dFdx(v_surface.x);
    N = normalize(N + normalize(T + 1e-9) * line * .13);
    base *= 1. + line * .10;
    // The pale shaft shows on long feathers.
    float shaft = smoothstep(.055, .02, abs(u)) * smoothstep(.27, .40, len) * (1. - v * .7);
    base = mix(base, base * .45 + .02, shaft * .8);
    base *= .93 + .14 * noise(v_rest * 60.);
    occ = mix(.74, 1., smoothstep(0., .55, v));
    wrap = .45;
  } else if (mat == 1) {
    float n = noise(v_rest * 130.);
    base *= .80 + .34 * n;
    N = normalize(N + (vec3(noise(v_rest * 130. + 3.), noise(v_rest * 130. + 7.), n) - .5) * .25);
    rough = .5; wrap = .5;
  } else if (mat == 2) {
    base *= .90 + .18 * noise(v_rest * vec3(50., 14., 14.));
    rough = .33; f0 = .045; wrap = .45;
  } else if (mat == 3) {
    rough = .07; f0 = .05; wrap = 0.;
  } else if (mat == 4) {
    vec3 q = v_rest * vec3(9., 48., 48.);
    float g = noise(q) * .55 + noise(q * 2.7) * .3 + noise(q * 7.) * .15;
    float crack = smoothstep(.46, .36, noise(v_rest * vec3(3., 34., 34.) + 9.));
    base *= mix(.55, 1.45, g) * (1. - crack * .5);
    base = mix(base, vec3(.20, .22, .15), smoothstep(.45, .85, noise(v_rest * 9.)) * .2);
    N = normalize(N + (vec3(0., noise(q + 5.), noise(q + 11.)) - .5) * .8);
    rough = .85;
  } else {
    occ = .5;
  }

  float nl = dot(N, L), lit = clamp((nl + wrap) / (1. + wrap), 0., 1.);
  float sh = mix(1., shadow(), smoothstep(-.35, .15, nl));
  vec3 key = vec3(3.0, 2.72, 2.35);
  vec3 sun = key * lit * mix(vec3(.10, .13, .15), vec3(1.), sh);
  vec3 amb = mix(u_ground * .55, vec3(.62, .74, .86), N.y * .5 + .5) * occ;
  float low = mix(.62, 1., smoothstep(-.15, .55, v_pos.y)); // the branch shades the belly
  if (mat == 4) low = 1.;
  vec3 c = base * (sun * .62 * occ + amb * low * .85);
  // Light scattered through thin feather edges.
  float back = pow(clamp(dot(-L, V) * .5 + .5, 0., 1.), 3.);
  if (mat == 0) c += base * key * back * sh * .10;

  vec3 H = normalize(L + V);
  float nv = clamp(dot(N, V), 0., 1.), fres = f0 + (1. - f0) * pow(1. - nv, 5.);
  float spec = ggx(clamp(dot(N, H), 0., 1.), rough) * f0 * clamp(nl, 0., 1.) * sh;
  c += key * spec;
  vec3 R = reflect(-V, N);
  float gloss = mat == 3 ? 1. : mat == 2 ? .55 : .12;
  c += sky(R, rough) * fres * gloss * occ;
  if (mat == 0) { // a soft structural sheen, bluer at grazing angles
    float g = pow(1. - nv, 3.);
    c += (base * vec3(.5, .85, 1.2) + .012) * g * (amb + sun * .3) * .55;
  }
  o = vec4(pow(aces(mix(vec3(dot(c, vec3(.25, .6, .15))), c, .93) * .84), vec3(1. / 2.2)), 1.);
  if (mat == 4) { // the branch melts away at the sides
    float a = smoothstep(4.6, 2.2, abs(v_rest.x));
    o *= a;
  }
}"#;

const UNIFORMS: [&str; 8] = ["u_bones", "u_light_proj", "u_view_proj", "u_fluff", "u_eye", "u_key", "u_ground", "u_shadow"];

pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

impl Camera {
    const TARGET: V3 = v(0.0, 0.48, 0.0);
    const FOV: f32 = 0.46;

    pub fn eye(&self, aspect: f32) -> V3 {
        // Stand back far enough that the bird fits a narrow window too.
        let dist = 5.0 * self.zoom * (0.80 / aspect).max(1.0);
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Self::TARGET + v(sy * cp, sp, cy * cp) * dist
    }
    /// Direction from the eye through a point of the canvas, both axes -1 to 1, y up.
    pub fn ray(&self, aspect: f32, x: f32, y: f32) -> (V3, V3) {
        let eye = self.eye(aspect);
        let ahead = (Self::TARGET - eye).norm();
        let right = ahead.cross(v(0.0, 1.0, 0.0)).norm();
        let up = right.cross(ahead);
        let t = (Self::FOV / 2.0).tan();
        (eye, (ahead + right * (x * t * aspect) + up * (y * t)).norm())
    }
}

/// A program with its uniforms looked up once, in the order of `UNIFORMS`.
struct Program(WebGlProgram, [Option<WebGlUniformLocation>; 8]);

pub struct Renderer {
    gl: Gl,
    main: Program,
    depth: Program,
    vao: WebGlVertexArrayObject,
    buffers: [Option<WebGlBuffer>; 2],
    count: i32,
    casting: i32,
    shadow: WebGlTexture,
    shadow_size: i32,
    frame: WebGlFramebuffer,
    pub fine: bool,
    pub rig: Rig,
}

fn compile(gl: &Gl, vs: &str, fs: &str) -> Result<Program, JsValue> {
    let program = gl.create_program().ok_or("no program")?;
    for (kind, src) in [(Gl::VERTEX_SHADER, format!("{SKINNING}{vs}")), (Gl::FRAGMENT_SHADER, fs.to_string())] {
        let s = gl.create_shader(kind).ok_or("no shader")?;
        gl.shader_source(&s, &src);
        gl.compile_shader(&s);
        if !gl.get_shader_parameter(&s, Gl::COMPILE_STATUS).is_truthy() {
            return Err(gl.get_shader_info_log(&s).unwrap_or_default().into());
        }
        gl.attach_shader(&program, &s);
    }
    gl.link_program(&program);
    if !gl.get_program_parameter(&program, Gl::LINK_STATUS).is_truthy() {
        return Err(gl.get_program_info_log(&program).unwrap_or_default().into());
    }
    let at = UNIFORMS.map(|n| gl.get_uniform_location(&program, n));
    Ok(Program(program, at))
}

impl Renderer {
    /// `fine` is the full bird; otherwise fewer triangles and cheaper shadows, for phones.
    pub fn new(canvas: &HtmlCanvasElement, fine: bool) -> Result<Renderer, JsValue> {
        let options = js_sys::Object::new();
        js_sys::Reflect::set(&options, &"antialias".into(), &true.into())?;
        let gl: Gl = canvas.get_context_with_context_options("webgl2", &options)?.ok_or("WebGL2 is not available")?.dyn_into()?;
        let (shadow_size, taps) = if fine { (2048, 2) } else { (1024, 1) };
        let main_fs = MAIN_FS.replace("SHADOW_SIZE", &format!("{shadow_size}.")).replace("TAPS", &taps.to_string());
        let (main, depth) = (compile(&gl, MAIN_VS, &main_fs)?, compile(&gl, DEPTH_VS, DEPTH_FS)?);
        let rig = Rig::new();
        let mesh = bird::build(&rig, fine);

        let vao = gl.create_vertex_array().ok_or("no vertex array")?;
        gl.bind_vertex_array(Some(&vao));
        let buffers = [gl.create_buffer(), gl.create_buffer()];
        gl.bind_buffer(Gl::ARRAY_BUFFER, buffers[0].as_ref());
        let verts = js_sys::Float32Array::from(mesh.verts.as_slice());
        gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &verts, Gl::STATIC_DRAW);
        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, buffers[1].as_ref());
        let index = js_sys::Uint32Array::from(mesh.index.as_slice());
        gl.buffer_data_with_array_buffer_view(Gl::ELEMENT_ARRAY_BUFFER, &index, Gl::STATIC_DRAW);
        let mut at = 0;
        for (i, n) in [3, 3, 3, 4, 4, 4].into_iter().enumerate() {
            gl.enable_vertex_attrib_array(i as u32);
            gl.vertex_attrib_pointer_with_i32(i as u32, n, Gl::FLOAT, false, STRIDE as i32 * 4, at * 4);
            at += n;
        }

        let shadow = gl.create_texture().ok_or("no texture")?;
        gl.bind_texture(Gl::TEXTURE_2D, Some(&shadow));
        gl.tex_storage_2d(Gl::TEXTURE_2D, 1, Gl::DEPTH_COMPONENT24, shadow_size, shadow_size);
        for (k, x) in [
            (Gl::TEXTURE_MIN_FILTER, Gl::LINEAR),
            (Gl::TEXTURE_MAG_FILTER, Gl::LINEAR),
            (Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE),
            (Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE),
            (Gl::TEXTURE_COMPARE_MODE, Gl::COMPARE_REF_TO_TEXTURE),
        ] {
            gl.tex_parameteri(Gl::TEXTURE_2D, k, x as i32);
        }
        let frame = gl.create_framebuffer().ok_or("no framebuffer")?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&frame));
        gl.framebuffer_texture_2d(Gl::FRAMEBUFFER, Gl::DEPTH_ATTACHMENT, Gl::TEXTURE_2D, Some(&shadow), 0);
        gl.enable(Gl::DEPTH_TEST);
        Ok(Renderer { gl, main, depth, vao, buffers, count: mesh.index.len() as i32, casting: if fine { mesh.index.len() } else { mesh.solid } as i32, shadow, shadow_size, frame, fine, rig })
    }

    pub fn draw(&self, pose: &Pose, cam: &Camera, size: (i32, i32), ground: V3) {
        let gl = &self.gl;
        let mut bones = Vec::with_capacity(BONES * 12);
        for m in self.rig.solve(pose) {
            let [x, y, z, t] = m.0;
            bones.extend([x.0, y.0, z.0, t.0, x.1, y.1, z.1, t.1, x.2, y.2, z.2, t.2]);
        }
        let aspect = size.0 as f32 / size.1.max(1) as f32;
        let (eye, target) = (cam.eye(aspect), Camera::TARGET);
        let view_proj = mul4(&perspective(Camera::FOV, aspect, 0.5, 40.0), &look_at(eye, target));
        let key = v(-0.50, 0.72, 0.62).norm();
        let light = mul4(&ortho(1.45, 0.5, 8.0), &look_at(v(0.0, 0.5, 0.0) + key * 4.0, v(0.0, 0.5, 0.0)));

        gl.bind_vertex_array(Some(&self.vao));
        let setup = |p: &Program| {
            gl.use_program(Some(&p.0));
            let u = |n: usize| p.1[n].as_ref();
            gl.uniform4fv_with_f32_array(u(0), &bones);
            gl.uniform_matrix4fv_with_f32_array(u(1), false, &light);
            gl.uniform_matrix4fv_with_f32_array(u(2), false, &view_proj);
            gl.uniform1f(u(3), pose.fluff);
            gl.uniform3f(u(4), eye.0, eye.1, eye.2);
            gl.uniform3f(u(5), key.0, key.1, key.2);
            gl.uniform3f(u(6), ground.0, ground.1, ground.2);
            gl.uniform1i(u(7), 0);
        };
        gl.bind_texture(Gl::TEXTURE_2D, None);
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&self.frame));
        gl.viewport(0, 0, self.shadow_size, self.shadow_size);
        gl.clear(Gl::DEPTH_BUFFER_BIT);
        setup(&self.depth);
        gl.draw_elements_with_i32(Gl::TRIANGLES, self.casting, Gl::UNSIGNED_INT, 0);

        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        gl.viewport(0, 0, size.0, size.1);
        gl.clear_color(0.0, 0.0, 0.0, 0.0);
        gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);
        gl.active_texture(Gl::TEXTURE0);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&self.shadow));
        setup(&self.main);
        gl.draw_elements_with_i32(Gl::TRIANGLES, self.count, Gl::UNSIGNED_INT, 0);
    }
}

impl Drop for Renderer {
    /// Changing the level of detail builds a new bird on the same canvas; give back the old one's memory.
    fn drop(&mut self) {
        for b in &self.buffers {
            self.gl.delete_buffer(b.as_ref());
        }
        self.gl.delete_vertex_array(Some(&self.vao));
        self.gl.delete_texture(Some(&self.shadow));
        self.gl.delete_framebuffer(Some(&self.frame));
        self.gl.delete_program(Some(&self.main.0));
        self.gl.delete_program(Some(&self.depth.0));
    }
}
