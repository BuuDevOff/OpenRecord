// Gives a source a color. Open Record runs `effect` on the graphics card, for
// each pixel of the picture: `uv` goes from 0 to 1, right and down.
//
// The settings of effect.json are param(0), param(1) and so on, in order: a
// number and a toggle are in .x, a color is .rgba from 0 to 1.
//
// Inside an effect a color is multiplied by its alpha: that of a transparent
// pixel is 0, and what is returned is written the same way.

fn effect(uv: vec2f) -> vec4f {
  let amount = param(0).x / 100.0;
  let tint = param(1);
  let keep_light = param(2).x;

  let seen = picture(uv);
  let light = dot(seen.rgb, vec3f(0.2126, 0.7152, 0.0722));
  let level = mix(seen.a, light, keep_light);
  let color = mix(seen.rgb, tint.rgb * level, amount * tint.a);
  return vec4f(color, seen.a);
}
