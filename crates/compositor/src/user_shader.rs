//! What one shader of the user's is, wherever it is drawn (the screen's chain, the keyboard):
//! its source brought to the GLSL ES 1.00 smithay's texture and pixel programs take, whether it
//! reads the time, and whether each pixel keeps to itself.

use smithay::backend::renderer::gles::GlesRenderer;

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
    if identifiers(&code).any(|w| matches!(w, "dFdx" | "dFdy" | "fwidth"))
        && !code.contains("GL_OES_standard_derivatives")
    {
        extensions.push_str("#extension GL_OES_standard_derivatives : enable\n");
    }
    let mut out_name = None;
    let mut body = String::new();
    for line in code.lines() {
        let words: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || c == ';')
            .filter(|w| !w.is_empty())
            .collect();
        let decl = |qualifier: &str| {
            let rest = words
                .iter()
                .skip_while(|w| **w != qualifier)
                .skip(1)
                .filter(|w| !matches!(**w, "highp" | "mediump" | "lowp"));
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
    let local = !identifiers(&code).any(|w| matches!(w, "dFdx" | "dFdy" | "fwidth"))
        && squeezed.matches("texture2D(").count()
            == squeezed.matches("texture2D(tex,v_texcoord)").count();
    let mut out = out_name.map_or(String::new(), |name| {
        format!("#define {name} gl_FragColor\n")
    });
    // ES 3.00's textureSize is gone in 1.00; the only texture is the screen.
    if identifiers(&code).any(|w| w == "textureSize") {
        out.push_str("uniform vec2 subline_texture_size;\n#define textureSize(s, l) ivec2(subline_texture_size)\n");
    }
    let glsl = format!(
        "#version 100\n//_DEFINES_\n{extensions}#ifdef GL_FRAGMENT_PRECISION_HIGH\nprecision highp float;\n#else\nprecision mediump float;\n#endif\nvarying vec2 v_coords;\n#define v_texcoord vec2(v_coords.x, 1.0 - v_coords.y)\n{out}{body}"
    );
    Ok(Prepared {
        glsl,
        animated,
        local,
    })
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
    code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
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
pub fn reads_time(renderer: &mut GlesRenderer, glsl: &str) -> Option<bool> {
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
            let (v, f) = (
                shader(ffi::VERTEX_SHADER, VERTEX.as_ptr().cast()),
                shader(ffi::FRAGMENT_SHADER, fragment.as_ptr()),
            );
            let program = gl.CreateProgram();
            gl.AttachShader(program, v);
            gl.AttachShader(program, f);
            gl.LinkProgram(program);
            let mut linked = 0;
            gl.GetProgramiv(program, ffi::LINK_STATUS, &mut linked);
            let active = |name: &[u8]| gl.GetUniformLocation(program, name.as_ptr().cast()) >= 0;
            let reads =
                (linked != 0).then(|| active(b"time\0") || active(b"pointer_pressed_times\0"));
            gl.DeleteProgram(program);
            gl.DeleteShader(v);
            gl.DeleteShader(f);
            reads
        })
        .ok()
        .flatten()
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
        assert!(
            sized
                .glsl
                .contains("#define textureSize(s, l) ivec2(subline_texture_size)"),
            "{}",
            sized.glsl
        );
        assert!(
            !prepare(HYPRLAND_100)
                .unwrap()
                .glsl
                .contains("subline_texture_size")
        );
    }

    #[test]
    fn a_glsl_300_shader_is_brought_down_to_100() {
        let p = prepare(HYPRLAND_300).unwrap();
        assert!(!p.animated, "`time` only in a comment");
        assert!(
            p.glsl.starts_with("#version 100\n//_DEFINES_\n"),
            "{}",
            p.glsl
        );
        assert!(p.glsl.contains("#define fragColor gl_FragColor"));
        assert!(
            p.glsl.contains("vec4 c = texture2D(tex, v_texcoord);"),
            "{}",
            p.glsl
        );
        assert!(!p.glsl.contains("#version 300"));
        assert!(!p.glsl.contains("in vec2 v_texcoord"));
        assert!(!p.glsl.contains("out vec4"));
        assert!(!p.glsl.contains("comment"));
        assert_eq!(p.glsl.matches("#version").count(), 1);
        let body = p
            .glsl
            .split("#define fragColor gl_FragColor\n")
            .nth(1)
            .unwrap();
        assert_eq!(
            body.lines().count(),
            HYPRLAND_300.lines().count(),
            "the user's lines stay where they were"
        );
    }

    #[test]
    fn a_glsl_100_shader_keeps_its_calls_and_animates_with_time() {
        let p = prepare(HYPRLAND_100).unwrap();
        assert!(p.animated);
        assert!(p.glsl.contains("gl_FragColor = texture2D(tex, v_texcoord)"));
        assert!(!p.glsl.contains("texture2D2D"));
        assert!(!p.glsl.contains("varying vec2 v_texcoord"));
        assert!(p.glsl.contains(
            "varying vec2 v_coords;\n#define v_texcoord vec2(v_coords.x, 1.0 - v_coords.y)"
        ));
    }

    #[test]
    fn extensions_go_before_the_precision() {
        let p = prepare(
            "#version 300 es\n#extension GL_OES_standard_derivatives : enable\nvoid main() {}\n",
        )
        .unwrap();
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
        assert_eq!(
            texture_calls("vec4 a = texture (tex, uv); float texture_size; mytexture(x);"),
            "vec4 a = texture2D (tex, uv); float texture_size; mytexture(x);"
        );
    }

    #[test]
    fn the_crt_shader_prepares() {
        let p = prepare(include_str!("../tests/shaders/crt.frag")).unwrap();
        assert!(p.animated);
        assert!(p.glsl.contains("#define fragColor gl_FragColor"));
        assert!(
            p.glsl
                .contains("#extension GL_OES_standard_derivatives : enable"),
            "it calls fwidth"
        );
        assert!(!p.glsl.contains(" texture("));
        assert!(!p.glsl.contains("in vec2 v_texcoord"));
    }
}
