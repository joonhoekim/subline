//! The screen shaders (`[shaders] chain`, or `display.shader` alone): each display's frame is drawn
//! offscreen, then through each fragment shader of the user's in turn (a texture each between),
//! the last to the screen, as Hyprland's `decoration:screen_shader`. Knobs (`#define`s with a
//! range, `subline_config::shaders`) are set in the source before it compiles.
//! Hyprland's shaders run as they are: `v_texcoord` (0..1, y up), `tex`, `time`, `screen_size`
//! (also `fullSize`, `screenSize`), `wl_output`, `pointer_position`, `pointer_pressed_positions`
//! and `pointer_pressed_times`; GLSL ES 3.00 sources are brought down to the 1.00 the renderer's
//! vertex stage speaks. GLES only.
//!
//! The screen's colour (`color/`) goes through here too where a display's hardware does not
//! take it: after the user's shader in the same pass, or alone.

use std::{collections::VecDeque, sync::Arc, time::Instant};

use smithay::{
    backend::renderer::{
        Bind, Frame as _, Offscreen, Renderer as _,
        damage::OutputDamageTracker,
        element::{Element, Id, Kind, RenderElement, RenderElementStates},
        gles::{GlesError, GlesFrame, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName, UniformType},
        utils::{CommitCounter, DamageSet, OpaqueRegions},
    },
    output::Output,
    utils::{Buffer, Logical, Physical, Point, Rectangle, Scale, Size, Transform, user_data::UserDataMap},
};
use subline_config::file::Watch;

use crate::{render::clear, state::Subline};

/// As many presses as Hyprland keeps.
pub const PRESSES: usize = 32;
/// As many tiles as a shader is told of.
pub const TILES: usize = 16;

/// A source ready for the renderer.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub glsl: String,
    /// It reads the time, so every frame differs and the display draws continuously.
    pub animated: bool,
    /// Each pixel comes from that pixel alone (every sample at `v_texcoord`, no derivatives): a
    /// change in the frame changes only its own pixels through the shader.
    pub local: bool,
}

/// The user's source as a GLSL ES 1.00 texture shader, or why it cannot be one.
pub fn prepare(source: &str) -> Result<Prepared, String> {
    let code = strip_comments(source);
    if !identifiers(&code).any(|w| w == "main") {
        return Err("no main()".into());
    }
    let animated = identifiers(&code).any(|w| w == "time" || w == "pointer_pressed_times");
    let mut extensions = String::new();
    if identifiers(&code).any(|w| matches!(w, "dFdx" | "dFdy" | "fwidth")) && !code.contains("GL_OES_standard_derivatives") {
        extensions.push_str("#extension GL_OES_standard_derivatives : enable\n");
    }
    let mut out_name = None;
    let mut body = String::new();
    for line in code.lines() {
        let words: Vec<&str> = line.split(|c: char| c.is_whitespace() || c == ';').filter(|w| !w.is_empty()).collect();
        let decl = |qualifier: &str| {
            let rest = words.iter().skip_while(|w| **w != qualifier).skip(1).filter(|w| !matches!(**w, "highp" | "mediump" | "lowp"));
            let rest: Vec<&&str> = rest.collect();
            (rest.len() == 2 && words.iter().any(|w| *w == qualifier)).then(|| (*rest[0], *rest[1]))
        };
        let trimmed = line.trim_start();
        if trimmed.starts_with("#version") {
            body.push('\n');
        } else if trimmed.starts_with("#extension") {
            extensions.push_str(trimmed);
            extensions.push('\n');
            body.push('\n');
        } else if matches!(decl("in").or(decl("varying")), Some(("vec2", "v_texcoord"))) {
            body.push('\n');
        } else if let Some(("vec4", name)) = decl("out") {
            out_name = Some(name.to_owned());
            body.push('\n');
        } else {
            body.push_str(&texture_calls(line));
            body.push('\n');
        }
    }
    let squeezed: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let local = !identifiers(&code).any(|w| matches!(w, "dFdx" | "dFdy" | "fwidth")) && squeezed.matches("texture2D(").count() == squeezed.matches("texture2D(tex,v_texcoord)").count();
    let mut out = out_name.map_or(String::new(), |name| format!("#define {name} gl_FragColor\n"));
    // ES 3.00's textureSize is gone in 1.00; the only texture is the screen.
    if identifiers(&code).any(|w| w == "textureSize") {
        out.push_str("uniform vec2 subline_texture_size;\n#define textureSize(s, l) ivec2(subline_texture_size)\n");
    }
    let glsl = format!(
        "#version 100\n//_DEFINES_\n{extensions}#ifdef GL_FRAGMENT_PRECISION_HIGH\nprecision highp float;\n#else\nprecision mediump float;\n#endif\nvarying vec2 v_coords;\n#define v_texcoord vec2(v_coords.x, 1.0 - v_coords.y)\n{out}{body}"
    );
    Ok(Prepared { glsl, animated, local })
}

/// Comments blanked out, lines kept where they were.
fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('/', Some('/')) => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                    }
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    out
}

fn identifiers(code: &str) -> impl Iterator<Item = &str> {
    code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
}

/// `texture(` as `texture2D(`.
fn texture_calls(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find("texture") {
        let before = rest[..i].chars().next_back();
        let after = &rest[i + "texture".len()..];
        let word = !before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        out.push_str(&rest[..i]);
        if word && after.trim_start().starts_with('(') {
            out.push_str("texture2D");
        } else {
            out.push_str("texture");
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Whether `glsl`, linked on its own, still has the time (or the presses' ages) as an active
/// uniform; None when it does not link here (the renderer says why).
fn reads_time(renderer: &mut GlesRenderer, glsl: &str) -> Option<bool> {
    use smithay::backend::renderer::gles::ffi;
    const VERTEX: &str = "#version 100\nattribute vec2 vert;\nvarying vec2 v_coords;\nvoid main() { v_coords = vert; gl_Position = vec4(vert, 0.0, 1.0); }\n\0";
    let fragment = std::ffi::CString::new(glsl.replace("//_DEFINES_", "")).ok()?;
    renderer
        .with_context(|gl| unsafe {
            let shader = |kind: u32, source: *const std::ffi::c_char| {
                let s = gl.CreateShader(kind);
                gl.ShaderSource(s, 1, &source, std::ptr::null());
                gl.CompileShader(s);
                s
            };
            let (v, f) = (shader(ffi::VERTEX_SHADER, VERTEX.as_ptr().cast()), shader(ffi::FRAGMENT_SHADER, fragment.as_ptr()));
            let program = gl.CreateProgram();
            gl.AttachShader(program, v);
            gl.AttachShader(program, f);
            gl.LinkProgram(program);
            let mut linked = 0;
            gl.GetProgramiv(program, ffi::LINK_STATUS, &mut linked);
            let active = |name: &[u8]| gl.GetUniformLocation(program, name.as_ptr().cast()) >= 0;
            let reads = (linked != 0).then(|| active(b"time\0") || active(b"pointer_pressed_times\0"));
            gl.DeleteProgram(program);
            gl.DeleteShader(v);
            gl.DeleteShader(f);
            reads
        })
        .ok()
        .flatten()
}

/// A frame for shaders to read. Sampled past its edge it gives the edge, as Hyprland's screen
/// does: a shader that reads off-screen (curvature, noise offsets) does not see the other side
/// tiled in.
fn screen_texture(renderer: &mut GlesRenderer, size: Size<i32, Physical>) -> Result<GlesTexture, GlesError> {
    use smithay::backend::renderer::gles::ffi;
    let texture: GlesTexture = renderer.create_buffer(smithay::backend::allocator::Fourcc::Abgr8888, (size.w, size.h).into())?;
    renderer.with_context(|gl| unsafe {
        gl.BindTexture(ffi::TEXTURE_2D, texture.tex_id());
        gl.TexParameteri(ffi::TEXTURE_2D, ffi::TEXTURE_WRAP_S, ffi::CLAMP_TO_EDGE as i32);
        gl.TexParameteri(ffi::TEXTURE_2D, ffi::TEXTURE_WRAP_T, ffi::CLAMP_TO_EDGE as i32);
        gl.BindTexture(ffi::TEXTURE_2D, 0);
    })?;
    Ok(texture)
}

/// The uniforms a screen shader may read, as the program is compiled with them.
pub fn uniform_names() -> Vec<UniformName<'static>> {
    let mut names = vec![
        UniformName::new("time", UniformType::_1f),
        UniformName::new("screen_size", UniformType::_2f),
        UniformName::new("fullSize", UniformType::_2f),
        UniformName::new("screenSize", UniformType::_2f),
        UniformName::new("subline_texture_size", UniformType::_2f),
        UniformName::new("wl_output", UniformType::_1i),
        UniformName::new("pointer_position", UniformType::_2f),
    ];
    for i in 0..PRESSES {
        names.push(UniformName::new(format!("pointer_pressed_positions[{i}]"), UniformType::_2f));
        names.push(UniformName::new(format!("pointer_pressed_times[{i}]"), UniformType::_1f));
    }
    names.push(UniformName::new("subline_tile_count", UniformType::_1i));
    names.push(UniformName::new("subline_focus", UniformType::_4f));
    for i in 0..TILES {
        names.push(UniformName::new(format!("subline_tiles[{i}]"), UniformType::_4f));
        names.push(UniformName::new(format!("subline_tile_marks[{i}]"), UniformType::_2f));
    }
    for row in COLOR_ROWS {
        names.push(UniformName::new(row, UniformType::_3f));
    }
    names.push(UniformName::new("subline_invert", UniformType::_1f));
    names
}

const COLOR_ROWS: [&str; 3] = ["subline_r", "subline_g", "subline_b"];

/// The shader with the screen's colour after it: its `main` runs first, then the frame's colour
/// is inverted by `subline_invert` and put through the matrix.
fn with_color(glsl: &str) -> String {
    let header = "varying vec2 v_coords;\n";
    let glsl = glsl.replacen(header, &format!("{header}#define main subline_main\n"), 1);
    format!(
        "{glsl}\n#undef main\nuniform vec3 subline_r;\nuniform vec3 subline_g;\nuniform vec3 subline_b;\nuniform float subline_invert;\nvoid main() {{\n    subline_main();\n    vec3 c = mix(gl_FragColor.rgb, vec3(gl_FragColor.a) - gl_FragColor.rgb, subline_invert);\n    gl_FragColor = vec4(dot(subline_r, c), dot(subline_g, c), dot(subline_b, c), gl_FragColor.a);\n}}\n"
    )
}

/// What the colour asks of a pass through the shader: none is the frame as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    pub rows: [[f32; 3]; 3],
    pub invert: f32,
}

impl Default for Tint {
    fn default() -> Self {
        Self { rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], invert: 0.0 }
    }
}

impl Tint {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// A shader of no one's: the frame as it is, for the colour alone.
fn plain() -> Arc<Prepared> {
    static PLAIN: std::sync::OnceLock<Arc<Prepared>> = std::sync::OnceLock::new();
    PLAIN.get_or_init(|| Arc::new(prepare("varying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() { gl_FragColor = texture2D(tex, v_texcoord); }\n").expect("the plain shader"))).clone()
}

/// What a frame tells the shader. Positions are 0..1 across the display, y up as `v_texcoord`.
#[derive(Debug, Clone, PartialEq)]
pub struct Inputs {
    /// Seconds since the shader was loaded.
    pub time: f32,
    /// The frame's size in pixels.
    pub size: (f32, f32),
    pub output: i32,
    pub pointer: (f32, f32),
    /// The latest press first: where, and how many seconds ago.
    pub presses: Vec<((f32, f32), f32)>,
    /// Seconds since the start, for the presses there have not been.
    pub never: f32,
    /// The windows shown while the ribbon rests (none otherwise): left, bottom, width, height
    /// across the display (y up), their app's mark (`[shaders] marks`), and whether focused.
    pub tiles: Vec<([f32; 4], f32, bool)>,
    pub tint: Tint,
}

impl Inputs {
    /// What a shader that does not read the time sees change.
    fn steady(&self) -> Self {
        Self { time: 0.0, never: 0.0, presses: self.presses.iter().map(|(at, _)| (*at, 0.0)).collect(), ..self.clone() }
    }

    pub fn uniforms(&self) -> Vec<Uniform<'static>> {
        let mut u = vec![
            Uniform::new("time", self.time),
            Uniform::new("screen_size", self.size),
            Uniform::new("fullSize", self.size),
            Uniform::new("screenSize", self.size),
            Uniform::new("subline_texture_size", self.size),
            Uniform::new("wl_output", self.output),
            Uniform::new("pointer_position", self.pointer),
        ];
        for i in 0..PRESSES {
            let (at, age) = self.presses.get(i).copied().unwrap_or(((0.0, 0.0), self.never));
            u.push(Uniform::new(format!("pointer_pressed_positions[{i}]"), at));
            u.push(Uniform::new(format!("pointer_pressed_times[{i}]"), age));
        }
        let focus = self.tiles.iter().find(|t| t.2).map_or([0.0; 4], |t| t.0);
        u.push(Uniform::new("subline_tile_count", self.tiles.len().min(TILES) as i32));
        u.push(Uniform::new("subline_focus", (focus[0], focus[1], focus[2], focus[3])));
        for i in 0..TILES {
            let (r, mark, focused) = self.tiles.get(i).copied().unwrap_or(([0.0; 4], 0.0, false));
            u.push(Uniform::new(format!("subline_tiles[{i}]"), (r[0], r[1], r[2], r[3])));
            u.push(Uniform::new(format!("subline_tile_marks[{i}]"), (mark, if focused { 1.0f32 } else { 0.0 })));
        }
        for (row, name) in self.tint.rows.iter().zip(COLOR_ROWS) {
            u.push(Uniform::new(name, (row[0], row[1], row[2])));
        }
        u.push(Uniform::new("subline_invert", self.tint.invert));
        u
    }
}

/// `at` (logical, in the space) as 0..1 across `view`, y up.
fn across(at: Point<f64, Logical>, view: Rectangle<i32, Logical>) -> (f32, f32) {
    let x = (at.x - view.loc.x as f64) / view.size.w.max(1) as f64;
    let y = (at.y - view.loc.y as f64) / view.size.h.max(1) as f64;
    (x as f32, (1.0 - y) as f32)
}

/// One shader the settings name, loaded.
struct Loaded {
    name: String,
    watch: Watch,
    prepared: Option<Arc<Prepared>>,
    /// Why it does not run: it did not load, or (as the backend says) compile.
    error: Option<String>,
}

/// The shaders as the settings give them.
#[derive(Default, PartialEq)]
struct Wanted {
    names: Vec<String>,
    /// Each one's knobs turned.
    values: Vec<Vec<(String, f64)>>,
    /// Motion knobs at 0.
    still: bool,
}

/// The shaders the settings name, loaded.
#[derive(Default)]
pub struct ScreenShader {
    wanted: Wanted,
    stages: Vec<Loaded>,
    /// Counts loads, so a backend compiles each once.
    generation: u64,
    loaded: Option<Instant>,
    presses: VecDeque<(Point<f64, Logical>, Instant)>,
}

/// One display's frame through the shaders, as common code hands it to the backend.
pub struct Pass {
    pub stages: Vec<Arc<Prepared>>,
    pub generation: u64,
    pub inputs: Inputs,
    pub size: Size<i32, Physical>,
}

impl Subline {
    /// After the settings change: loads the shaders they name, or none.
    pub fn shader_configure(&mut self) {
        let names = self.settings.screen_shaders();
        let values = names.iter().map(|n| self.settings.shader_values(n).to_vec()).collect();
        let wanted = Wanted { names, values, still: self.settings.flag("appearance.reduce_motion") };
        if wanted == self.shader.wanted {
            return;
        }
        if wanted.names != self.shader.wanted.names {
            self.shader.stages = wanted.names.iter().map(|name| Loaded { name: name.clone(), watch: Watch::new(subline_config::shaders::path(name)), prepared: None, error: None }).collect();
        }
        self.shader.wanted = wanted;
        self.shader_load();
    }

    /// A file changed: loads them again.
    pub fn shader_poll(&mut self) {
        let mut changed = false;
        for stage in &mut self.shader.stages {
            changed |= stage.watch.changed();
        }
        if changed {
            self.shader_load();
        }
    }

    fn shader_load(&mut self) {
        let was = self.shader.stages.iter().any(|s| s.prepared.is_some());
        self.shader.generation += 1;
        let Wanted { values, still, .. } = &self.shader.wanted;
        for (stage, values) in self.shader.stages.iter_mut().zip(values) {
            stage.prepared = None;
            stage.error = None;
            if !self.caps.shader {
                tracing::info!(name = stage.name, "screen shader: not on this backend (GLES only), ignored");
                stage.error = Some("GLES only".into());
                continue;
            }
            let path = subline_config::shaders::path(&stage.name);
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| prepare(&subline_config::shaders::apply(&s, values, *still))) {
                Ok(prepared) => {
                    tracing::info!(path = %path.display(), animated = prepared.animated, "screen shader");
                    stage.prepared = Some(Arc::new(prepared));
                }
                Err(err) => {
                    tracing::warn!(path = %path.display(), %err, "screen shader: left out");
                    stage.error = Some(err);
                }
            }
        }
        let now = self.shader.stages.iter().any(|s| s.prepared.is_some());
        if now && !was {
            self.shader.loaded = Some(Instant::now());
        }
        if was || now {
            self.request_redraw();
        }
    }

    /// The emergency key: the user's shader set aside, or back, and the OSD says which.
    pub fn shader_toggle(&mut self) {
        self.shader_flip();
        self.osd_show(crate::osd::OsdKind::Shaders(self.settings.flag("shaders.on")));
    }

    /// The user's shader set aside, or back. The screen's colour stays.
    pub fn shader_flip(&mut self) {
        let on = !self.settings.flag("shaders.on");
        tracing::info!(on, "screen shader: toggled");
        self.settings_set(&[("shaders.on", subline_config::Value::Bool(on))]);
        self.request_redraw();
    }

    /// The shaders named, in order, each running or why not.
    pub fn shader_states(&self) -> Vec<subline_ipc::ShaderState> {
        self.shader.stages.iter().map(|s| subline_ipc::ShaderState { name: s.name.clone(), error: s.error.clone(), animated: s.error.is_none() && s.prepared.as_ref().is_some_and(|p| p.animated) }).collect()
    }

    /// The backend could not compile these of `generation`'s shaders, by place among those that
    /// loaded.
    pub fn shader_compiled(&mut self, compiled: &Compiled) {
        if compiled.generation != self.shader.generation {
            return;
        }
        let loaded = self.shader.stages.iter_mut().filter(|s| s.prepared.is_some());
        for (i, stage) in loaded.enumerate() {
            if let Some((_, err)) = compiled.failed.iter().find(|(at, _)| *at == i) {
                stage.error = Some(err.clone());
            }
            if compiled.still.contains(&i)
                && let Some(p) = &stage.prepared
            {
                tracing::info!(name = stage.name, "screen shader: does not read the time with these knobs");
                stage.prepared = Some(Arc::new(Prepared { animated: false, ..(**p).clone() }));
            }
        }
        self.request_redraw();
    }

    /// A shader is named where one can run: control center's tile is there.
    pub fn shader_set(&self) -> bool {
        self.caps.shader && !self.shader.stages.is_empty()
    }

    /// Control center's tile is there: a shader is named, or a preset waits to be picked.
    pub fn shader_offered(&self) -> bool {
        self.shader_set() || (self.caps.shader && !self.settings.shader_presets.is_empty())
    }

    /// Preset `name` on the screen, and the shaders on with it.
    pub fn shader_preset(&mut self, name: &str) {
        tracing::info!(name, "screen shader: preset");
        self.settings_edit(|text| {
            let text = subline_config::shaders::apply_preset(text, name)?;
            subline_config::edit(&text, "shaders.on", Some(subline_config::Value::Bool(true)))
        });
    }

    /// Drawn (not set aside), or none while no shader named loaded.
    pub fn shader_on(&self) -> Option<bool> {
        self.shader.stages.iter().any(|s| s.prepared.is_some()).then_some(self.settings.flag("shaders.on"))
    }

    /// The shaders as they draw now, in order: not set aside, and not on the lock unless the
    /// settings say.
    fn shader_current(&self) -> Vec<Arc<Prepared>> {
        let held = !self.settings.flag("shaders.on") || (self.lock.locked && !self.settings.flag("display.shader_lock"));
        if held {
            return Vec::new();
        }
        self.shader.stages.iter().filter_map(|s| s.prepared.clone()).collect()
    }

    /// A finger or a button went down at `at`.
    pub fn shader_press(&mut self, at: Point<f64, Logical>) {
        if self.shader_on().is_none() {
            return;
        }
        self.shader.presses.push_front((at, Instant::now()));
        self.shader.presses.truncate(PRESSES);
    }

    /// What the screen's colour asks of `output`'s pass: the matrix where its hardware does
    /// not take it, and the invert.
    fn shader_tint(&self, output: &Output) -> Tint {
        let look = self.color.look(self.frame);
        let path = self.color.path(output, &look, self.caps.shader);
        let m = if path == crate::color::Path::Shader { look.matrix.0 } else { subline_color::Matrix::IDENTITY.0 };
        Tint { rows: m.map(|row| row.map(|v| v as f32)), invert: look.invert as f32 }
    }

    /// What `output`'s frame goes through, if a shader is on or the colour needs one.
    /// A shader that reads the time (or the presses' ages) changes the screen every frame.
    pub fn shader_animated(&self) -> bool {
        self.caps.shader && self.shader_current().iter().any(|p| p.animated)
    }

    /// The windows `output` shows while its ribbon rests, as a shader is told of them.
    fn shader_tiles(&self, output: &Output, view: Rectangle<i32, Logical>, now: Instant) -> Vec<([f32; 4], f32, bool)> {
        let Some(i) = self.displays.list.iter().position(|d| &d.output == output) else { return Vec::new() };
        let desk = &self.displays.list[i].desk;
        if desk.shell.view != subline_ipc::View::Ribbon || (desk.camera.view_zoom(now) - 1.0).abs() > 1e-3 {
            return Vec::new();
        }
        let focus = self.grids.get(self.grid_of_display(i)).active_window();
        desk.cells
            .iter()
            .filter_map(|(w, _)| {
                let g = crate::state::tile_geometry(&self.space, w)?.intersection(view)?;
                let (x, top) = across(g.loc.to_f64(), view);
                let (w_, h) = (g.size.w as f32 / view.size.w.max(1) as f32, g.size.h as f32 / view.size.h.max(1) as f32);
                let mark = self.settings.shader_mark(crate::ipc::ipc_window(w).app_id.as_deref().unwrap_or_default()) as f32;
                Some(([x, top - h, w_, h], mark, focus == Some(w)))
            })
            .take(TILES)
            .collect()
    }

    pub fn shader_pass(&self, output: &Output, scale: f64) -> Option<Pass> {
        let tint = if self.caps.shader { self.shader_tint(output) } else { Tint::default() };
        let current = self.shader_current();
        let (stages, generation) = match current.is_empty() {
            false => (current, self.shader.generation),
            true if !tint.is_plain() => (vec![plain()], 0),
            true => return None,
        };
        let view = self.space.output_geometry(output)?;
        let size = view.size.to_f64().to_physical(scale).to_i32_round();
        let now = Instant::now();
        let pointer = self.seat.get_pointer().map_or(Point::default(), |p| p.current_location());
        let output_index = self.displays.list.iter().map(|d| &d.output).chain(self.displays.mirrors.iter().map(|m| &m.output)).position(|o| o == output);
        let inputs = Inputs {
            time: self.shader.loaded.map_or(0.0, |t| now.duration_since(t).as_secs_f32()),
            size: (size.w as f32, size.h as f32),
            output: output_index.map_or(0, |i| i as i32),
            pointer: across(pointer, view),
            presses: self.shader.presses.iter().map(|(at, when)| (across(*at, view), now.duration_since(*when).as_secs_f32())).collect(),
            never: now.duration_since(self.start_time).as_secs_f32(),
            tiles: self.shader_tiles(output, view, now),
            tint,
        };
        Some(Pass { stages, generation, inputs, size })
    }
}

/// A display's frame drawn offscreen, upside down as GL keeps framebuffers, for the shader.
struct Frame {
    output: Output,
    texture: GlesTexture,
    size: Size<i32, Physical>,
    damage: OutputDamageTracker,
    fresh: bool,
    id: Id,
    commit: CommitCounter,
    last: Option<Inputs>,
    /// What each recent commit changed; None for the whole frame.
    history: VecDeque<(CommitCounter, Option<Vec<Rectangle<i32, Physical>>>)>,
    /// The frame through each shader but the last, in order, as of `drawn`.
    between: Vec<GlesTexture>,
    drawn: Option<CommitCounter>,
}

/// Commits whose damage is kept, as many as buffers a display goes round.
const HISTORY: usize = 4;

/// The backend's side: the compiled program and each display's offscreen frame.
/// What became of a generation's shaders on the GPU, by their place among those loaded.
#[derive(Debug, Default)]
pub struct Compiled {
    pub generation: u64,
    /// Those that did not compile, and why.
    pub failed: Vec<(usize, String)>,
    /// Those that name the time but do not read it once their knobs are in (a motion knob at
    /// 0, or the time behind `#if`): the compiler left the uniform out.
    pub still: Vec<usize>,
}

#[derive(Default)]
pub struct Stage {
    /// Each shader's program, in order, compiled for a generation; None where one did not.
    programs: Option<(u64, Vec<Option<GlesTexProgram>>)>,
    /// What compiling a generation found; taken once.
    pub compiled: Option<Compiled>,
    offscreen: Vec<Frame>,
}

impl Stage {
    /// `output`'s offscreen frame goes (it is gone, or draws without the shader).
    pub fn forget(&mut self, output: &Output) {
        self.offscreen.retain(|o| &o.output != output);
    }

    /// `elements` drawn offscreen and handed back as one element through the shader, with what
    /// became of each (for presentation feedback); None draws them as they are (no shader, or it
    /// failed).
    pub fn apply<E: RenderElement<GlesRenderer>>(&mut self, renderer: &mut GlesRenderer, pass: Option<Pass>, output: &Output, scale: f64, elements: &[E]) -> Option<(ShaderElement, RenderElementStates)> {
        let Some(pass) = pass else {
            self.forget(output);
            return None;
        };
        if self.programs.as_ref().is_none_or(|(g, _)| *g != pass.generation) {
            let mut compiled = Compiled { generation: pass.generation, ..Default::default() };
            let failed = &mut compiled.failed;
            let programs = pass
                .stages
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    renderer
                        .compile_custom_texture_shader(&with_color(&p.glsl), &uniform_names())
                        .inspect_err(|err| {
                            tracing::warn!(?err, "screen shader: does not compile, left out");
                            failed.push((i, format!("{err}")));
                        })
                        .ok()
                })
                .collect();
            compiled.still = pass.stages.iter().enumerate().filter(|(_, p)| p.animated && reads_time(renderer, &with_color(&p.glsl)) == Some(false)).map(|(i, _)| i).collect();
            self.programs = Some((pass.generation, programs));
            self.compiled = Some(compiled);
            for o in &mut self.offscreen {
                o.last = None;
                o.drawn = None;
            }
        }
        let programs: Vec<GlesTexProgram> = self.programs.as_ref()?.1.iter().flatten().cloned().collect();
        let (last, between) = programs.split_last()?;
        match self.draw(renderer, output, pass.size, scale, elements, &pass, between) {
            Ok((o, states)) => {
                let texture = o.between.last().unwrap_or(&o.texture).clone();
                Some((ShaderElement { id: o.id.clone(), commit: o.commit, texture, size: pass.size, program: last.clone(), uniforms: pass.inputs.uniforms(), history: o.history.iter().cloned().collect() }, states))
            }
            Err(err) => {
                tracing::warn!(?err, "screen shader: offscreen frame");
                self.forget(output);
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw<E: RenderElement<GlesRenderer>>(&mut self, renderer: &mut GlesRenderer, output: &Output, size: Size<i32, Physical>, scale: f64, elements: &[E], pass: &Pass, between: &[GlesTexProgram]) -> Result<(&Frame, RenderElementStates), GlesError> {
        let i = match self.offscreen.iter().position(|o| &o.output == output && o.size == size) {
            Some(i) => i,
            None => {
                self.offscreen.retain(|o| &o.output != output);
                let texture = screen_texture(renderer, size)?;
                let damage = OutputDamageTracker::new(size, scale, Transform::Flipped180);
                self.offscreen.push(Frame { output: output.clone(), texture, size, damage, fresh: true, id: Id::new(), commit: CommitCounter::default(), last: None, history: VecDeque::new(), between: Vec::new(), drawn: None });
                self.offscreen.len() - 1
            }
        };
        let o = &mut self.offscreen[i];
        let age = if o.fresh { 0 } else { 1 };
        let fresh = o.fresh;
        let (damage, states) = {
            let mut target = renderer.bind(&mut o.texture)?;
            let result = o.damage.render_output(renderer, &mut target, age, elements, clear()).map_err(|_| GlesError::FramebufferBindingError)?;
            (result.damage.cloned(), result.states)
        };
        o.fresh = false;
        let steady = pass.inputs.steady();
        let uniforms = o.last.as_ref() != Some(&steady);
        let animated = pass.stages.iter().any(|p| p.animated);
        if damage.is_some() || animated || uniforms {
            o.commit.increment();
            // Through shaders that read only each pixel's own, the frame's damage is the screen's.
            let whole = fresh || uniforms || animated || pass.stages.iter().any(|p| !p.local);
            o.history.push_back((o.commit, if whole { None } else { damage }));
            if o.history.len() > HISTORY {
                o.history.pop_front();
            }
        }
        o.last = Some(steady);
        if o.between.len() != between.len() {
            o.between = (0..between.len()).map(|_| screen_texture(renderer, size)).collect::<Result<_, _>>()?;
            o.drawn = None;
        }
        if o.drawn != Some(o.commit) {
            // Colour is the last shader's: those before it pass the frame's as it is.
            let uniforms = Inputs { tint: Tint::default(), ..pass.inputs.clone() }.uniforms();
            let whole = Rectangle::from_size(size);
            let src = Rectangle::from_size((size.w as f64, size.h as f64).into());
            for (i, program) in between.iter().enumerate() {
                let (done, rest) = o.between.split_at_mut(i);
                let from = done.last().unwrap_or(&o.texture).clone();
                let mut target = renderer.bind(&mut rest[0])?;
                // Kept upside down as the offscreen frame is, so each shader sees it alike.
                let mut frame = renderer.render(&mut target, size, Transform::Flipped180)?;
                frame.render_texture_from_to(&from, src, whole, &[whole], &[], Transform::Normal, 1.0, Some(program), &uniforms)?;
                let _ = frame.finish()?;
            }
            o.drawn = Some(o.commit);
        }
        Ok((o, states))
    }
}

/// The offscreen frame through the shader, over the whole display. It changes only when the
/// frame or the uniforms do, so a still screen stays still.
#[derive(Debug)]
pub struct ShaderElement {
    id: Id,
    commit: CommitCounter,
    texture: GlesTexture,
    size: Size<i32, Physical>,
    program: GlesTexProgram,
    uniforms: Vec<Uniform<'static>>,
    history: Vec<(CommitCounter, Option<Vec<Rectangle<i32, Physical>>>)>,
}

impl Element for ShaderElement {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        self.commit
    }

    /// The commits since `commit`, each its own damage where the shader keeps to each pixel;
    /// the whole screen where one does not or it is older than the history.
    fn damage_since(&self, _: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        let whole = || DamageSet::from_slice(&[Rectangle::from_size(self.size)]);
        let Some(since) = commit else { return whole() };
        if since == self.commit {
            return DamageSet::default();
        }
        let Some(at) = self.history.iter().position(|(c, _)| *c == since) else { return whole() };
        let mut rects = Vec::new();
        for (_, damage) in &self.history[at + 1..] {
            match damage {
                Some(d) => rects.extend_from_slice(d),
                None => return whole(),
            }
        }
        DamageSet::from_slice(&rects)
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size((self.size.w as f64, self.size.h as f64).into())
    }

    fn geometry(&self, _: Scale<f64>) -> Rectangle<i32, Physical> {
        Rectangle::from_size(self.size)
    }

    fn opaque_regions(&self, _: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::from_slice(&[Rectangle::from_size(self.size)])
    }

    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl RenderElement<GlesRenderer> for ShaderElement {
    fn draw(&self, frame: &mut GlesFrame<'_, '_>, src: Rectangle<f64, Buffer>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], opaque: &[Rectangle<i32, Physical>], _: Option<&UserDataMap>) -> Result<(), GlesError> {
        frame.render_texture_from_to(&self.texture, src, dst, damage, opaque, Transform::Normal, 1.0, Some(&self.program), &self.uniforms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HYPRLAND_300: &str = "#version 300 es
// a comment with texture( and time in it
precision highp float;
in vec2 v_texcoord;
layout(location = 0) out vec4 fragColor;
uniform sampler2D tex;
uniform vec2 screen_size;

void main() {
    vec4 c = texture(tex, v_texcoord); /* texture(tex,
    v_texcoord) */
    fragColor = vec4(c.rgb * 0.5, 1.0);
}
";

    const HYPRLAND_100: &str = "precision mediump float;
varying vec2 v_texcoord;
uniform sampler2D tex;
uniform float time;
void main() {
    gl_FragColor = texture2D(tex, v_texcoord) * (0.5 + 0.5 * sin(time));
}
";

    #[test]
    fn a_shader_keeping_to_each_pixel_is_local() {
        let invert = "varying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() { vec4 c = texture2D( tex , v_texcoord ); gl_FragColor = vec4(1.0 - c.rgb, 1.0); }\n";
        assert!(prepare(invert).unwrap().local);
        let blur = "varying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() { gl_FragColor = texture2D(tex, v_texcoord + vec2(0.01, 0.0)); }\n";
        assert!(!prepare(blur).unwrap().local, "a neighbour read");
        assert!(prepare(HYPRLAND_300).unwrap().local);
        let sized = prepare("#version 300 es\nprecision highp float;\nin vec2 v_texcoord;\nuniform sampler2D tex;\nout vec4 o;\nvoid main() { vec2 px = 1.0 / vec2(textureSize(tex, 0)); o = texture(tex, v_texcoord + px); }\n").unwrap();
        assert!(sized.glsl.contains("#define textureSize(s, l) ivec2(subline_texture_size)"), "{}", sized.glsl);
        assert!(!prepare(HYPRLAND_100).unwrap().glsl.contains("subline_texture_size"));
        assert!(plain().local);
    }

    #[test]
    fn a_glsl_300_shader_is_brought_down_to_100() {
        let p = prepare(HYPRLAND_300).unwrap();
        assert!(!p.animated, "`time` only in a comment");
        assert!(p.glsl.starts_with("#version 100\n//_DEFINES_\n"), "{}", p.glsl);
        assert!(p.glsl.contains("#define fragColor gl_FragColor"));
        assert!(p.glsl.contains("vec4 c = texture2D(tex, v_texcoord);"), "{}", p.glsl);
        assert!(!p.glsl.contains("#version 300"));
        assert!(!p.glsl.contains("in vec2 v_texcoord"));
        assert!(!p.glsl.contains("out vec4"));
        assert!(!p.glsl.contains("comment"));
        assert_eq!(p.glsl.matches("#version").count(), 1);
        let body = p.glsl.split("#define fragColor gl_FragColor\n").nth(1).unwrap();
        assert_eq!(body.lines().count(), HYPRLAND_300.lines().count(), "the user's lines stay where they were");
    }

    #[test]
    fn a_glsl_100_shader_keeps_its_calls_and_animates_with_time() {
        let p = prepare(HYPRLAND_100).unwrap();
        assert!(p.animated);
        assert!(p.glsl.contains("gl_FragColor = texture2D(tex, v_texcoord)"));
        assert!(!p.glsl.contains("texture2D2D"));
        assert!(!p.glsl.contains("varying vec2 v_texcoord"));
        assert!(p.glsl.contains("varying vec2 v_coords;\n#define v_texcoord vec2(v_coords.x, 1.0 - v_coords.y)"));
    }

    #[test]
    fn extensions_go_before_the_precision() {
        let p = prepare("#version 300 es\n#extension GL_OES_standard_derivatives : enable\nvoid main() {}\n").unwrap();
        let ext = p.glsl.find("#extension").unwrap();
        assert!(ext < p.glsl.find("precision").unwrap());
        assert_eq!(p.glsl.matches("#extension").count(), 1);
    }

    #[test]
    fn a_source_without_main_is_refused() {
        assert!(prepare("uniform float time;\n").is_err());
        assert!(prepare("// void main() {}\n").is_err(), "only in a comment");
    }

    #[test]
    fn texture_is_renamed_only_as_a_call() {
        assert_eq!(texture_calls("vec4 a = texture (tex, uv); float texture_size; mytexture(x);"), "vec4 a = texture2D (tex, uv); float texture_size; mytexture(x);");
    }

    #[test]
    fn the_crt_shader_prepares() {
        let p = prepare(include_str!("../tests/shaders/crt.frag")).unwrap();
        assert!(p.animated);
        assert!(p.glsl.contains("#define fragColor gl_FragColor"));
        assert!(p.glsl.contains("#extension GL_OES_standard_derivatives : enable"), "it calls fwidth");
        assert!(!p.glsl.contains(" texture("));
        assert!(!p.glsl.contains("in vec2 v_texcoord"));
    }

    #[test]
    fn uniforms_name_every_press_and_fill_the_missing_ones() {
        let inputs = Inputs { time: 1.5, size: (1600.0, 2560.0), output: 1, pointer: (0.25, 0.75), presses: vec![((0.5, 0.5), 0.1)], never: 99.0, tiles: Vec::new(), tint: Tint::default() };
        let uniforms = inputs.uniforms();
        let names = uniform_names();
        assert_eq!(uniforms.len(), names.len());
        for (u, n) in uniforms.iter().zip(&names) {
            assert_eq!(u.name, n.name, "same order");
        }
        let value = |name: &str| format!("{:?}", uniforms.iter().find(|u| u.name == name).unwrap().value);
        assert_eq!(value("pointer_pressed_times[0]"), format!("{:?}", smithay::backend::renderer::gles::UniformValue::_1f(0.1)));
        assert_eq!(value("pointer_pressed_times[1]"), format!("{:?}", smithay::backend::renderer::gles::UniformValue::_1f(99.0)), "never pressed: since the start");
        assert_eq!(value("screenSize"), value("screen_size"));
        assert_eq!(value("wl_output"), format!("{:?}", smithay::backend::renderer::gles::UniformValue::_1i(1)));
    }

    #[test]
    fn positions_are_across_the_display_with_y_up() {
        let view = Rectangle::new((1000, 0).into(), (800, 400).into());
        assert_eq!(across((1000.0, 0.0).into(), view), (0.0, 1.0), "top left");
        assert_eq!(across((1400.0, 400.0).into(), view), (0.5, 0.0));
    }

    /// On a GPU's render node, offscreen; skipped where there is none.
    mod gles {
        use smithay::{
            backend::{
                allocator::{Fourcc, gbm::GbmDevice},
                egl::{EGLContext, EGLDisplay},
                renderer::{
                    ExportMem, TextureMapping,
                    element::{Kind, solid::{SolidColorBuffer, SolidColorRenderElement}},
                },
            },
            output::{PhysicalProperties, Subpixel},
            utils::DeviceFd,
        };

        use super::super::*;

        const W: i32 = 64;
        const H: i32 = 32;

        fn renderer() -> Option<GlesRenderer> {
            let file = std::fs::OpenOptions::new().read(true).write(true).open("/dev/dri/renderD128").ok()?;
            let gbm = GbmDevice::new(DeviceFd::from(std::os::fd::OwnedFd::from(file))).ok()?;
            // Safety: the display lives as long as the renderer that owns its context.
            let display = unsafe { EGLDisplay::new(gbm).ok()? };
            let context = EGLContext::new(&display).ok()?;
            unsafe { GlesRenderer::new(context).ok() }
        }

        fn output() -> Output {
            Output::new("test".into(), PhysicalProperties { size: (0, 0).into(), subpixel: Subpixel::Unknown, make: String::new(), model: String::new(), serial_number: String::new() })
        }

        fn pass(source: &str, generation: u64) -> Pass {
            let inputs = Inputs { time: 0.0, size: (W as f32, H as f32), output: 0, pointer: (0.25, 0.75), presses: Vec::new(), never: 10.0, tiles: Vec::new(), tint: Tint::default() };
            Pass { stages: vec![Arc::new(prepare(source).unwrap())], generation, inputs, size: (W, H).into() }
        }

        /// Red over blue: the top half red.
        fn scene() -> Vec<SolidColorRenderElement> {
            let red = SolidColorBuffer::new((W, H / 2), [1.0, 0.0, 0.0, 1.0]);
            let blue = SolidColorBuffer::new((W, H / 2), [0.0, 0.0, 1.0, 1.0]);
            vec![SolidColorRenderElement::from_buffer(&red, (0, 0), 1.0, 1.0, Kind::Unspecified), SolidColorRenderElement::from_buffer(&blue, (0, H / 2), 1.0, 1.0, Kind::Unspecified)]
        }

        /// The element as it lands on a screen: rows from the top, RGBA.
        fn shown(renderer: &mut GlesRenderer, element: ShaderElement) -> Vec<u8> {
            let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, (W, H).into()).unwrap();
            let mapping = {
                let mut target = renderer.bind(&mut texture).unwrap();
                let mut damage = OutputDamageTracker::new((W, H), 1.0, Transform::Normal);
                damage.render_output(renderer, &mut target, 0, &[element], [0.0, 0.0, 0.0, 1.0]).unwrap();
                renderer.copy_framebuffer(&target, Rectangle::from_size((W, H).into()), Fourcc::Abgr8888).unwrap()
            };
            let flipped = mapping.flipped();
            let bytes = renderer.map_texture(&mapping).unwrap().to_vec();
            let rows: Vec<&[u8]> = bytes.chunks(W as usize * 4).collect();
            if flipped { rows.concat() } else { rows.into_iter().rev().collect::<Vec<_>>().concat() }
        }

        fn pixel(rgba: &[u8], x: i32, y: i32) -> [u8; 3] {
            let i = (y * W + x) as usize * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2]]
        }

        #[test]
        fn a_hyprland_shader_sees_the_frame_upright_with_y_up() {
            let Some(mut r) = renderer() else { return eprintln!("no render node: skipped") };
            let mut stage = Stage::default();
            let o = output();
            let same = "#version 300 es\nprecision highp float;\nin vec2 v_texcoord;\nout vec4 fragColor;\nuniform sampler2D tex;\nvoid main() { fragColor = texture(tex, v_texcoord); }\n";
            let (element, _) = stage.apply(&mut r, Some(pass(same, 1)), &o, 1.0, &scene()).unwrap();
            let rgba = shown(&mut r, element);
            assert_eq!(pixel(&rgba, 10, 2), [255, 0, 0], "red on top");
            assert_eq!(pixel(&rgba, 10, H - 2), [0, 0, 255]);

            let y = "precision highp float;\nvarying vec2 v_texcoord;\nuniform vec2 pointer_position;\nvoid main() { gl_FragColor = vec4(v_texcoord.y, pointer_position, 1.0); }\n";
            let (element, _) = stage.apply(&mut r, Some(pass(y, 2)), &o, 1.0, &scene()).unwrap();
            let rgba = shown(&mut r, element);
            assert!(pixel(&rgba, 10, 0)[0] > 240, "y is 1 at the top: {:?}", pixel(&rgba, 10, 0));
            assert!(pixel(&rgba, 10, H - 1)[0] < 15);
            assert_eq!(pixel(&rgba, 10, 10)[1..], [64, 191], "the pointer");
        }

        #[test]
        fn the_crt_shader_compiles() {
            let Some(mut r) = renderer() else { return eprintln!("no render node: skipped") };
            let mut stage = Stage::default();
            let crt = pass(include_str!("../tests/shaders/crt.frag"), 1);
            assert!(stage.apply(&mut r, Some(crt), &output(), 1.0, &scene()).is_some());
        }

        #[test]
        fn a_broken_shader_leaves_the_frame_as_it_is() {
            let Some(mut r) = renderer() else { return eprintln!("no render node: skipped") };
            let mut stage = Stage::default();
            let broken = pass("void main() { gl_FragColor = nope; }\n", 1);
            assert!(stage.apply(&mut r, Some(broken), &output(), 1.0, &scene()).is_none());
            let broken = pass("void main() { gl_FragColor = nope; }\n", 1);
            assert!(stage.apply(&mut r, Some(broken), &output(), 1.0, &scene()).is_none(), "not tried again");
        }

        #[test]
        fn a_still_frame_keeps_its_commit_and_time_moves_it() {
            let Some(mut r) = renderer() else { return eprintln!("no render node: skipped") };
            let mut stage = Stage::default();
            let o = output();
            let still = "varying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() { gl_FragColor = texture2D(tex, v_texcoord); }\n";
            let elements = scene();
            let first = stage.apply(&mut r, Some(pass(still, 1)), &o, 1.0, &elements).unwrap().0;
            let mut later = pass(still, 1);
            later.inputs.time = 5.0;
            let second = stage.apply(&mut r, Some(later), &o, 1.0, &elements).unwrap().0;
            assert_eq!((first.id(), first.current_commit()), (second.id(), second.current_commit()), "nothing new to draw");
            let moving = "uniform float time;\nvoid main() { gl_FragColor = vec4(fract(time)); }\n";
            let a = stage.apply(&mut r, Some(pass(moving, 2)), &o, 1.0, &elements).unwrap().0;
            let b = stage.apply(&mut r, Some(pass(moving, 2)), &o, 1.0, &elements).unwrap().0;
            assert_ne!(a.current_commit(), b.current_commit(), "every frame differs");
        }
    }
}
