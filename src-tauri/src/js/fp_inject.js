(() => {
  const FP = __FP_JSON__;

  // Nao mexe em paginas internas do navegador (chrome://, devtools://...).
  if (!/^(https?|file|about|blob|data):$/.test(location.protocol)) return;

  // ---- protecao contra deteccao por Function.prototype.toString ----
  const natives = new WeakMap();
  const nativeToString = Function.prototype.toString;
  const fakeToString = { toString() { return natives.has(this) ? natives.get(this) : nativeToString.call(this); } }.toString;
  natives.set(fakeToString, 'function toString() { [native code] }');
  Object.defineProperty(Function.prototype, 'toString', { value: fakeToString, writable: true, configurable: true });
  const mask = (fn, label) => { natives.set(fn, 'function ' + label + '() { [native code] }'); return fn; };

  // getter no prototype, como o navegador de verdade (e sem `prototype` proprio)
  const getter = (proto, prop, value) => {
    if (!proto || !(prop in proto)) return;
    const g = Object.getOwnPropertyDescriptor({ get [prop]() { return value; } }, prop).get;
    mask(g, 'get ' + prop);
    Object.defineProperty(proto, prop, { get: g, set: undefined, enumerable: true, configurable: true });
  };

  // ---- o que o CDP nao cobre: memoria, tela ----
  if (typeof Navigator !== 'undefined') getter(Navigator.prototype, 'deviceMemory', FP.device_memory);
  if (typeof Screen !== 'undefined') {
    getter(Screen.prototype, 'width', FP.screen_w);
    getter(Screen.prototype, 'height', FP.screen_h);
    getter(Screen.prototype, 'availWidth', FP.screen_w);
    getter(Screen.prototype, 'availHeight', FP.screen_h - 40);
    getter(Screen.prototype, 'colorDepth', 24);
    getter(Screen.prototype, 'pixelDepth', 24);
  }
  try {
    const g = Object.getOwnPropertyDescriptor({ get devicePixelRatio() { return FP.pixel_ratio; } }, 'devicePixelRatio').get;
    mask(g, 'get devicePixelRatio');
    Object.defineProperty(window, 'devicePixelRatio', { get: g, set: undefined, enumerable: true, configurable: true });
  } catch (e) {}

  // ---- WebGL: vendor/renderer "unmasked" ----
  const patchGL = (proto) => {
    if (!proto) return;
    const orig = proto.getParameter;
    const patched = {
      getParameter(p) {
        if (p === 37445) return FP.webgl_vendor;
        if (p === 37446) return FP.webgl_renderer;
        return orig.apply(this, arguments);
      }
    }.getParameter;
    mask(patched, 'getParameter');
    Object.defineProperty(proto, 'getParameter', { value: patched, writable: true, configurable: true, enumerable: true });
  };
  patchGL(window.WebGLRenderingContext && WebGLRenderingContext.prototype);
  patchGL(window.WebGL2RenderingContext && WebGL2RenderingContext.prototype);

  // ---- Canvas: ruido deterministico (mesma semente = mesmo resultado, sempre) ----
  const seed = (Number(BigInt(FP.canvas_noise_seed) & 0xffffffffn) >>> 0) || 1;
  const noise = (data) => {
    for (let i = 0; i < data.length; i += 4) {
      let x = (seed ^ Math.imul(i + 1, 0x9e3779b1)) >>> 0;
      x ^= x >>> 15; x = Math.imul(x, 0x2c1b3c6d); x ^= x >>> 12; x = Math.imul(x, 0x297a2d39); x ^= x >>> 15;
      if ((x & 0x3ff) < 4) data[i + ((x >>> 10) % 3)] ^= 1;
    }
  };
  if (window.CanvasRenderingContext2D && window.HTMLCanvasElement) {
    const origGet = CanvasRenderingContext2D.prototype.getImageData;
    const getImageData = {
      getImageData(sx, sy, sw, sh) {
        const img = origGet.apply(this, arguments);
        noise(img.data);
        return img;
      }
    }.getImageData;
    mask(getImageData, 'getImageData');
    Object.defineProperty(CanvasRenderingContext2D.prototype, 'getImageData', { value: getImageData, writable: true, configurable: true, enumerable: true });

    // exporta uma COPIA com ruido: o canvas original nao muda (chamadas repetidas dao o mesmo resultado)
    const noisyCopy = (src) => {
      const w = src.width, h = src.height;
      if (!w || !h) return null;
      const c = document.createElement('canvas');
      c.width = w; c.height = h;
      const x = c.getContext('2d');
      x.drawImage(src, 0, 0);
      const img = origGet.call(x, 0, 0, w, h);
      noise(img.data);
      x.putImageData(img, 0, 0);
      return c;
    };
    const wrap = (name, patched) => {
      const orig = HTMLCanvasElement.prototype[name];
      if (!orig) return;
      mask(patched(orig), name);
    };
    const defs = {
      toDataURL: (orig) => {
        const f = { toDataURL() { let t = this; try { t = noisyCopy(this) || this; } catch (e) {} return orig.apply(t, arguments); } }.toDataURL;
        Object.defineProperty(HTMLCanvasElement.prototype, 'toDataURL', { value: f, writable: true, configurable: true, enumerable: true });
        return f;
      },
      toBlob: (orig) => {
        const f = { toBlob(callback) { let t = this; try { t = noisyCopy(this) || this; } catch (e) {} return orig.apply(t, arguments); } }.toBlob;
        Object.defineProperty(HTMLCanvasElement.prototype, 'toBlob', { value: f, writable: true, configurable: true, enumerable: true });
        return f;
      }
    };
    wrap('toDataURL', defs.toDataURL);
    wrap('toBlob', defs.toBlob);
  }
})();
