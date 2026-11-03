// Ripples — each touch sends a ring through the keys' picture.
precision mediump float;
varying vec2 v_texcoord;
uniform sampler2D tex;
uniform vec2 pointer_pressed_positions[8];
uniform float pointer_pressed_times[8];
uniform vec2 subline_osk_size;

#define SPEED 1.0 // @0.2..3.0 how fast a ring spreads
#define STRENGTH 0.012 // @0.0..0.04 how far it bends the keys

void main() {
    vec2 aspect = vec2(subline_osk_size.x / max(subline_osk_size.y, 1.0), 1.0);
    vec2 offset = vec2(0.0);
    for (int i = 0; i < 8; i++) {
        float age = pointer_pressed_times[i];
        if (age < 1.0) {
            vec2 d = (v_texcoord - pointer_pressed_positions[i]) * aspect;
            float r = length(d);
            float front = age * SPEED * 1.2;
            float wave = sin((r - front) * 60.0) * exp(-abs(r - front) * 30.0) * (1.0 - age);
            offset += d / max(r, 0.0001) * wave * STRENGTH / aspect;
        }
    }
    gl_FragColor = texture2D(tex, v_texcoord + offset);
}
