(() => {
  const FP = __FP_JSON__;

  // mesma protecao de Function.prototype.toString usada nas paginas
  const natives = new WeakMap();
  const nativeToString = Function.prototype.toString;
  const fakeToString = { toString() { return natives.has(this) ? natives.get(this) : nativeToString.call(this); } }.toString;
  natives.set(fakeToString, 'function toString() { [native code] }');
  Object.defineProperty(Function.prototype, 'toString', { value: fakeToString, writable: true, configurable: true });

  const getter = (proto, prop, value) => {
    if (!proto || !(prop in proto)) return;
    const g = Object.getOwnPropertyDescriptor({ get [prop]() { return value; } }, prop).get;
    natives.set(g, 'function get ' + prop + '() { [native code] }');
    Object.defineProperty(proto, prop, { get: g, set: undefined, enumerable: true, configurable: true });
  };

  // O CDP ja cobre UA, UA-CH e idiomas nos workers; faltam plataforma e CPU/memoria.
  if (typeof WorkerNavigator !== 'undefined') {
    const P = WorkerNavigator.prototype;
    getter(P, 'platform', FP.platform);
    getter(P, 'hardwareConcurrency', FP.hardware_concurrency);
    getter(P, 'deviceMemory', FP.device_memory);
    getter(P, 'webdriver', false);
  }
})();
