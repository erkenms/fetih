// Draws the moving figure over the equipment page as the game does: in linear light, over the
// page behind it.
(async () => {
  const still = document.querySelector(".sheet .figure");
  const page = document.querySelector(".sheet > img");
  const { ms, textures, meshes, frames } =
    JSON.parse(document.querySelector(".sheet script").textContent);
  const canvas = document.createElement("canvas");
  const gl = canvas.getContext("webgl2", { antialias: false, depth: false });
  if (!gl) return;
  const [x, y, w, h] = still.dataset.rect.split(",").map(Number);
  const load = async src => {
    const img = new Image();
    img.src = src;
    await img.decode();
    return img;
  };
  const [behind, ...pictures] = await Promise.all([page.src, ...textures].map(load));
  const dpi = behind.naturalWidth / page.getAttribute("width");
  canvas.width = w * dpi;
  canvas.height = h * dpi;

  function program(vertex, fragment) {
    const p = gl.createProgram();
    for (const [type, code] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
      const shader = gl.createShader(type);
      gl.shaderSource(shader, "#version 300 es\nprecision highp float;\n" + code);
      gl.compileShader(shader);
      gl.attachShader(p, shader);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(p));
    return p;
  }
  const whole = `void main() {
    gl_Position = vec4(gl_VertexID == 1 ? 3 : -1, gl_VertexID == 2 ? 3 : -1, 0, 1);
  }`;
  const background = program(whole, `uniform sampler2D tex; uniform ivec3 at; out vec4 color;
  void main() {
    ivec2 px = ivec2(gl_FragCoord);
    vec4 c = texelFetch(tex, at.xy + ivec2(px.x, at.z - 1 - px.y), 0);
    color = vec4(c.rgb * c.a, c.a);
  }`);
  const finish = program(whole, `uniform sampler2D tex; out vec4 color;
  void main() {
    vec4 c = texelFetch(tex, ivec2(gl_FragCoord), 0);
    vec3 l = c.rgb / max(c.a, 1e-4);
    vec3 s = mix(1.055 * pow(l, vec3(1. / 2.4)) - .055, l * 12.92, lessThanEqual(l, vec3(.0031308)));
    color = vec4(s * c.a, c.a);
  }`);
  // `raw` is the game's `fs_raw`: a Direct3D blend of sRGB values, fitted to one in linear light.
  const solid = program(`uniform vec2 size;
  layout(location = 0) in vec3 at; layout(location = 1) in vec2 uv0;
  layout(location = 2) in vec4 color0; out vec2 uv; out vec4 color;
  void main() {
    uv = uv0;
    color = color0;
    gl_Position = vec4(at.x / size.x * 2. - 1., 1. - at.y / size.y * 2., at.z / 4096., 1);
  }`, `uniform sampler2D tex; uniform int kind; in vec2 uv; in vec4 color; out vec4 result;
  vec3 srgb(vec3 c) {
    return mix(1.055 * pow(c, vec3(1. / 2.4)) - .055, c * 12.92, lessThanEqual(c, vec3(.0031308)));
  }
  vec3 linear(vec3 c) {
    return mix(pow((c + .055) / 1.055, vec3(2.4)), c / 12.92, lessThanEqual(c, vec3(.04045)));
  }
  vec3 factor(float blend, vec3 s, float a, float d) {
    switch (int(round(blend))) {
      case 1: case 8: case 11: return vec3(0);
      case 2: case 7: return vec3(1);
      case 3: return s;
      case 4: return 1. - s;
      case 6: return vec3(1. - a);
      case 9: return vec3(d);
      case 10: return vec3(1. - d);
      default: return vec3(a);
    }
  }
  vec3 over(vec3 s, float a, float d) {
    vec3 r = s * factor(color.r, s, a, d) + d * factor(color.g, s, a, d);
    return linear(mix(vec3(d), clamp(r, 0., 1.), color.a));
  }
  void main() {
    vec4 c = texture(tex, uv, -.5);
    if (kind == 0) {
      float a = (c.a - .1) / max(fwidth(c.a), 1e-4) + .5;
      if (a <= 0.) discard;
      result = vec4(c.rgb * color.rgb, clamp(a, 0., 1.));
    } else if (kind == 5) {
      vec3 s = srgb(c.rgb), under = linear(vec3(.25, .4, .7));
      vec3 y0 = over(s, c.a, .25), y1 = over(s, c.a, .4), y2 = over(s, c.a, .7);
      vec3 k = clamp((y2 - y0) / (under.z - under.x), 0., 1.);
      float keep = min(k.r, min(k.g, k.b));
      vec3 add = (y0 + y1 + y2 - keep * (under.x + under.y + under.z)) / 3.;
      result = vec4(clamp(add, 0., 1.), 1. - keep);
    } else {
      result = c * color;
      if (kind < 3 && (c.a < .1 || result.a < .02)) discard;
    }
  }`);
  const kinds = ["opaque", "depth", "alpha", "over", "add", "raw"];

  function upload(img) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.SRGB8_ALPHA8, gl.RGBA, gl.UNSIGNED_BYTE, img);
    gl.generateMipmap(gl.TEXTURE_2D);
    return tex;
  }
  gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
  const under = upload(behind);
  const skins = pictures.map(upload);
  const [repeat, clamp] = [gl.REPEAT, gl.CLAMP_TO_EDGE].map(wrap => {
    const s = gl.createSampler();
    gl.samplerParameteri(s, gl.TEXTURE_WRAP_S, wrap);
    gl.samplerParameteri(s, gl.TEXTURE_WRAP_T, wrap);
    gl.samplerParameteri(s, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    return s;
  });

  const many = gl.createFramebuffer(), one = gl.createFramebuffer(), light = gl.createTexture();
  const size = [canvas.width, canvas.height];
  gl.bindFramebuffer(gl.FRAMEBUFFER, many);
  for (const [format, to] of [
    [gl.SRGB8_ALPHA8, gl.COLOR_ATTACHMENT0], [gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT],
  ]) {
    const buffer = gl.createRenderbuffer();
    gl.bindRenderbuffer(gl.RENDERBUFFER, buffer);
    gl.renderbufferStorageMultisample(gl.RENDERBUFFER, 4, format, ...size);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, to, gl.RENDERBUFFER, buffer);
  }
  gl.bindFramebuffer(gl.FRAMEBUFFER, one);
  gl.bindTexture(gl.TEXTURE_2D, light);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.SRGB8_ALPHA8, ...size);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, light, 0);

  // A list has all of x, then of y, and so on, each number as its step from the one before.
  function read(steps, parts, scale) {
    const n = steps.length / parts, out = new Float32Array(steps.length);
    let sum = 0;
    steps.forEach((step, i) => out[i % n * parts + Math.floor(i / n)] = (sum += step) / scale);
    return out;
  }
  function attribute(at, parts, data, use) {
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, data, use);
    gl.enableVertexAttribArray(at);
    gl.vertexAttribPointer(at, parts, gl.FLOAT, false, 0, 0);
    return buffer;
  }
  for (const mesh of meshes) {
    const uv = read(mesh.uv, 2, 4096);
    mesh.vao = gl.createVertexArray();
    gl.bindVertexArray(mesh.vao);
    mesh.at = attribute(0, 3, uv.length / 2 * 12, gl.STREAM_DRAW);
    attribute(1, 2, uv, gl.STATIC_DRAW);
    mesh.color = attribute(2, 4, uv.length / 2 * 16, gl.STREAM_DRAW);
    mesh.count = mesh.tris.length;
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint32Array(read(mesh.tris, 1, 1)), gl.STATIC_DRAW);
  }
  const none = gl.createVertexArray();
  for (const part of frames.flat()) {
    part.at = read(part.at, 3, 32);
    part.color = read(part.color, 4, 256);
    part.kind = kinds.indexOf(part.kind);
  }
  // Between two frames the figure is between their places; an effect stays as it is.
  function between(a, b, part, next, t) {
    return part.kind < 3 && next?.mesh === part.mesh ? a.map((v, i) => v + (b[i] - v) * t) : a;
  }

  gl.useProgram(background);
  gl.uniform3i(gl.getUniformLocation(background, "at"), x * dpi, y * dpi, canvas.height);
  gl.useProgram(solid);
  gl.uniform2f(gl.getUniformLocation(solid, "size"), w, h);
  const kindAt = gl.getUniformLocation(solid, "kind");
  function draw(now) {
    const time = now / ms % frames.length, i = Math.floor(time);
    const frame = frames[i], next = frames[(i + 1) % frames.length];
    gl.bindFramebuffer(gl.FRAMEBUFFER, many);
    gl.viewport(0, 0, ...size);
    gl.disable(gl.BLEND);
    gl.disable(gl.DEPTH_TEST);
    gl.depthMask(true);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.bindVertexArray(none);
    gl.bindSampler(0, null);
    gl.useProgram(background);
    gl.bindTexture(gl.TEXTURE_2D, under);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.useProgram(solid);
    gl.enable(gl.DEPTH_TEST);
    frame.forEach((part, k) => {
      const { kind } = part, mesh = meshes[part.mesh], to = next[k];
      gl.uniform1i(kindAt, kind);
      gl[kind === 0 ? "enable" : "disable"](gl.SAMPLE_ALPHA_TO_COVERAGE);
      gl[kind < 2 ? "disable" : "enable"](gl.BLEND);
      gl.depthMask(kind < 2);
      gl.depthFunc(kind < 2 ? gl.LESS : gl.LEQUAL);
      const color = kind !== 1;
      gl.colorMask(color, color, color, color);
      if (kind === 4) gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE, gl.ONE, gl.ONE);
      else gl.blendFuncSeparate(
        kind === 5 ? gl.ONE : gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.bindSampler(0, part.clamp ? clamp : repeat);
      gl.bindTexture(gl.TEXTURE_2D, skins[part.texture]);
      gl.bindVertexArray(mesh.vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, mesh.at);
      gl.bufferData(gl.ARRAY_BUFFER, between(part.at, to?.at, part, to, time - i), gl.STREAM_DRAW);
      gl.bindBuffer(gl.ARRAY_BUFFER, mesh.color);
      gl.bufferData(gl.ARRAY_BUFFER, between(part.color, to?.color, part, to, time - i), gl.STREAM_DRAW);
      gl.drawElements(gl.TRIANGLES, mesh.count, gl.UNSIGNED_INT, 0);
    });
    gl.colorMask(true, true, true, true);
    gl.disable(gl.SAMPLE_ALPHA_TO_COVERAGE);

    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, many);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, one);
    gl.blitFramebuffer(0, 0, ...size, 0, 0, ...size, gl.COLOR_BUFFER_BIT, gl.NEAREST);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.useProgram(finish);
    gl.bindVertexArray(none);
    gl.bindSampler(0, clamp);
    gl.bindTexture(gl.TEXTURE_2D, light);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  let start;
  requestAnimationFrame(function step(now) {
    draw(now - (start ??= now));
    if (still.isConnected) {
      canvas.className = still.className;
      canvas.style.cssText = still.style.cssText;
      still.replaceWith(canvas);
    }
    requestAnimationFrame(step);
  });
})();
