// Aurora — slow bands of colour behind the keys.
precision mediump float;
varying vec2 v_texcoord;
uniform float time;

#define SPEED 0.15 // @0.0..1.0 !motion how fast the bands drift

void main() {
    vec2 p = v_texcoord;
    float t = time * SPEED;
    float a = 0.5 + 0.5 * sin(p.x * 3.0 + t + sin(p.y * 4.0 - t * 1.3));
    float b = 0.5 + 0.5 * sin(p.x * 5.0 - t * 0.7 + 1.7);
    vec3 c = mix(vec3(0.04, 0.06, 0.10), vec3(0.05, 0.22, 0.24), a * 0.8);
    c = mix(c, vec3(0.16, 0.08, 0.26), b * 0.35 * (1.0 - p.y));
    gl_FragColor = vec4(c, 1.0);
}
