#version 300 es
// Darkens the picture the more, the brighter all of it is: a white window at
// night is no flash. 64 points tell how bright it is.
precision highp float;
in vec2 v_texcoord;
uniform sampler2D tex;
out vec4 fragColor;
const float MOST = 0.7;
void main() {
    float light = 0.0;
    for (int i = 0; i < 64; i++) {
        vec2 at = (vec2(float(i % 8), float(i / 8)) + 0.5) / 8.0;
        light += dot(texture(tex, at).rgb, vec3(0.2126, 0.7152, 0.0722));
    }
    vec4 pixel = texture(tex, v_texcoord);
    fragColor = vec4(pixel.rgb * (1.0 - MOST * light / 64.0), pixel.a);
}
