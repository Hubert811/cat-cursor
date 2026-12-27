(() => {
  const stage = document.querySelector('.nt-stage');
  if (!stage) return;
  const cat = stage.querySelector('.nt-sprite'), pointer = stage.querySelector('.nt-mouse');
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  let timer, x = 0.68, y = 0.38, last = 0;
  const aim = (a,b) => {
    x = Math.min(.93,Math.max(.07,a)); y = Math.min(.85,Math.max(.12,b));
    const w = stage.clientWidth, h = stage.clientHeight, left = x < .42;
    pointer.style.transform = 'translate(' + (w*x) + 'px,' + (h*y) + 'px)';
    const gap = reduced.matches ? 0 : 12;
    cat.style.transform = 'translate(' + Math.min(w-98,Math.max(0,w*x+(left?gap:-98-gap))) + 'px,' + Math.min(h-78,Math.max(2,h*y-40)) + 'px) scaleX(' + (left?-1:1) + ')';
  };
  const follow = e => {
    const rect = stage.getBoundingClientRect();
    aim((e.clientX-rect.left)/rect.width,(e.clientY-rect.top)/rect.height);
  };
  stage.addEventListener('pointermove',e=>{if(e.pointerType==='mouse')follow(e)});
  stage.addEventListener('pointerleave',e=>{if(e.pointerType==='mouse')aim(.68,.38)});
  stage.addEventListener('click',e=>{
    if(!e.detail) aim(last++%2?.68:.28,.38); else follow(e);
    stage.classList.add('catch');clearTimeout(timer);
    timer=setTimeout(()=>stage.classList.remove('catch'),650);
  });
  new ResizeObserver(()=>aim(x,y)).observe(stage);
})();
