// A new frame at every refresh, always a plain green: any other colour is an overlay's.
let n = 0;
(function frame() {
  document.body.style.background = `rgb(0,${100 + (n++ % 2) * 8},0)`;
  requestAnimationFrame(frame);
})();
