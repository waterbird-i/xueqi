// Provider keys are kept intact. Only the text on screen is localized.
export function effortName(key, chinese) {
  if (!key) return '固定';
  const names = {
    none:'关闭', minimal:'极低', low:'低', medium:'中', high:'高', xhigh:'超高',
    max:'最大', ultra:'极致', persistent:'持续',
  };
  if (!Object.hasOwn(names, key)) return key;
  return chinese ? names[key] : key[0].toUpperCase() + key.slice(1);
}

const effortStyles = {
  capsule:['悬停胶囊','悬停展开全部档位'],
  slider:['游标推子','拖动游标逐档调节'],
  spectrum:['光谱轨道','渐变色带指示强度'],
  wave:['谐波脉冲','波幅随强度变化'],
  classic:['经典分段','分段按钮直接选择'],
};

function effortElement(parent, tag, cls, text = '') {
  const el = document.createElement(tag);
  el.className = cls;
  el.textContent = text;
  parent.append(el);
  return el;
}

// 两种渲染器共用同一套轨道测量和波形绘制。节点与选择状态由各自的控件管理。
export function createEffortMotion(tiers, track, buttons, ticks, canvas) {
  let visible = false;
  const current = {};
  const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)');
  let frame = 0;
  function syncMotion() {
    if (frame) window.cancelAnimationFrame(frame);
    frame = 0;
    if (!visible || tiers.hidden || document.hidden) return;
    align();
    if (paint) frame = window.requestAnimationFrame(paint);
  }
  const resize = new ResizeObserver(syncMotion);
  resize.observe(tiers);
  window.addEventListener('visibilitychange', syncMotion);
  reduced?.addEventListener('change', syncMotion);

  // 只在控件可见时绘制，收起设置卡片或切换标签后停止请求新帧。
  function harmonic(n) {
    const ctx = canvas.getContext?.('2d');
    if (!ctx) return;
    let center, height, from, start;
    function paint(now) {
      frame = 0;
      if (!visible || tiers.hidden || document.hidden) return;
      const w = canvas.clientWidth, h = canvas.clientHeight;
      if (!w || !h) return;
      const ratio = window.devicePixelRatio || 1;
      const pw = Math.round(w*ratio), ph = Math.round(h*ratio);
      if (canvas.width !== pw || canvas.height !== ph) {
        canvas.width = pw;
        canvas.height = ph;
      }
      ctx.setTransform(pw/w, 0, 0, ph/h, 0, 0);
      ctx.clearRect(0, 0, w, h);
      const {index, rank} = current;
      const destination = (index+.5)/n, amplitude = [1.4,3.4,5.8,8][rank];
      const quiet = reduced?.matches;
      if (center == null || quiet) {
        center = destination;
        height = amplitude;
      }
      if (current.changed) {
        from = center;
        start = now;
        current.changed = false;
      }
      center += (destination-center)*.18;
      height += (amplitude-height)*.14;
      const t = quiet || start == null ? 1 : Math.min(1,(now-start)/300);
      const x0 = destination+(from == null ? 0 : from-destination)*(1-t)**3;
      const burst = 5.5*Math.sin(Math.PI*t);
      const phase = quiet ? .6 : now*[.0018,.0028,.004,.0054][rank];
      const cycles = [1.8,3,4.4,6.2][rank], mid = h*.53;
      const gaussian = x => Math.exp(-x*x);
      for (let layer = 0; layer <= rank; layer++) {
        ctx.strokeStyle = layer === 1 && rank === 3 ? '#ae83ff' : '#539cff';
        ctx.globalAlpha = .86-.18*layer;
        ctx.lineWidth = layer ? 1.05 : 1.55;
        const speed = phase*(1+.24*layer)+1.15*layer;
        ctx.beginPath();
        for (let x = 6; x <= w-6; x += 2) {
          const u = (x-6)/(w-12);
          const wave = height*(.28+.72*gaussian((u-center)/.26));
          const amp = (wave+burst*gaussian((u-x0)/.09))*Math.sin(Math.PI*u)*(1-.22*layer);
          const y = mid+amp*Math.sin(Math.PI*2*cycles*u-speed);
          if (x === 6) ctx.moveTo(x,y);
          else ctx.lineTo(x,y);
        }
        ctx.stroke();
      }
      ctx.globalAlpha = 1;
      const point = center*w;
      const light = ctx.createRadialGradient(point,mid,0,point,mid,12);
      light.addColorStop(0,rank === 3 ? '#9963ff66' : '#3c85e95c');
      light.addColorStop(1,'#3c85e900');
      ctx.fillStyle = light;
      ctx.fillRect(point-12,mid-12,24,24);
      if (!quiet) frame = window.requestAnimationFrame(paint);
    }
    return paint;
  }

  const paint = canvas && harmonic(buttons.length);
  function align(position = current.index) {
    const i = Math.floor(position), t = position-i;
    const a = buttons[i], b = buttons[Math.min(i+1, buttons.length-1)];
    const left = a.offsetLeft*(1-t)+b.offsetLeft*t;
    const width = a.offsetWidth*(1-t)+b.offsetWidth*t;
    track.style.setProperty('--x', left+'px');
    track.style.setProperty('--width', width+'px');
    ticks.forEach((tick, j) => {
      tick.style.setProperty('--lit', j/6 <= position+.04 ? 'var(--blue)' : 'var(--dim)');
      tick.style.setProperty('--lift', 1+.45*Math.max(0, 1-Math.abs(j/6-position)*3));
    });
  }
  // 按实际按钮边界命中，长列表横向滚动后仍按屏幕位置计算。
  function locate(clientX, smooth) {
    const i = buttons.findIndex(b => b.getBoundingClientRect().right > clientX);
    const index = i < 0 ? buttons.length - 1 : i;
    let pos = index;
    if (smooth) {
      const centers = buttons.map(b => {
        const box = b.getBoundingClientRect();
        return box.left+box.width/2;
      });
      const right = centers.findIndex(x => clientX <= x);
      if (right > 0) pos = right-1+(clientX-centers[right-1])/Math.max(1,centers[right]-centers[right-1]);
    }
    return [index, pos];
  }
  function move(index, position = index) {
    align(position);
    if (index === current.index) return;
    current.changed = current.index != null;
    current.index = index;
    current.rank = Math.round((buttons.length === 1 ? .5 : index / (buttons.length - 1)) * 3);
    if (paint && reduced?.matches) syncMotion();
  }
  function show(value) {
    if (visible === value) return;
    visible = value;
    syncMotion();
  }
  function dispose() {
    show(false);
    resize.disconnect?.();
    window.removeEventListener?.('visibilitychange', syncMotion);
    reduced?.removeEventListener('change', syncMotion);
  }
  return {move, locate, show, dispose};
}

export function createEffortControl(tiers, onCommit) {
  const add = effortElement;
  let prefs = {style:'wave', glow:true, chinese:false};
  let model, choice, active, visible = false;
  function render(container, levels, target) {
    container.replaceChildren();
    container.className = 'effort-control effort-' + prefs.style + (prefs.glow ? ' lit' : '');
    const title = add(container, 'div', 'tier-title', '思考强度');
    const value = add(title, 'small', '', '模型固定');
    active?.dispose();
    active = null;
    if (!levels.length) return;
    const track = add(container, 'div', 'effort-track');
    track.role = 'group';
    track.style.setProperty('--steps', levels.length);
    track.ariaLabel = '思考强度';
    const style = prefs.style, current = {};
    const band = style === 'spectrum' && add(track, 'i', 'band');
    const thumb = add(track, 'i', 'effort-thumb');
    thumb.ariaHidden = 'true';
    const canvas = style === 'wave' && add(track, 'canvas', 'effort-pulse');
    if (canvas) canvas.ariaHidden = 'true';
    const ticks = [];
    if (style === 'slider') {
      const marks = add(track, 'div', 'vernier');
      for (let i=0; i<=(levels.length-1)*6; i++) ticks.push(add(marks, 'i', i%6 ? '' : 'major'));
    }
    const buttons = levels.map((key, i) => {
      const label = effortName(key, prefs.chinese);
      const b = add(track, 'button', 'effort-stop', label);
      b.title = b.ariaLabel = label === key ? key : label + ' · ' + key;
      b.disabled = levels.length === 1;
      b.onclick = () => { select(i); commit(); };
      b.onkeydown = e => {
        if (e.isComposing || e.keyCode === 229 || e.altKey || e.ctrlKey || e.metaKey) return;
        const next = {ArrowLeft:i-1, ArrowUp:i-1, ArrowRight:i+1, ArrowDown:i+1,
          Home:0, End:levels.length-1}[e.key];
        if (next == null) return;
        e.preventDefault();
        const index = Math.max(0, Math.min(next, levels.length-1));
        if (index === current.index) return;
        select(index);
        buttons[index].focus();
        commit();
      };
      return b;
    });
    const motion = active = createEffortMotion(container, track, buttons, ticks, canvas);
    function commit() {
      if (visible && !tiers.hidden && active === motion) onCommit(target.effort);
    }
    function select(index, pos = index) {
      motion.move(index, pos);
      if (current.index === index) return;
      const rising = index > current.index;
      current.changed = current.index != null;
      current.index = index;
      target.effort = levels[index];
      const amount = levels.length === 1 ? 0.5 : index / (levels.length - 1);
      current.rank = Math.round(amount*3);
      container.className = 'effort-control effort-'+style+(prefs.glow ? ' lit' : '')+' rank-'+current.rank;
      if (band && current.changed) {
        band.replaceChildren();
        if (rising) add(band, 'i', '');
      }
      container.style.setProperty('--effort-strength', amount);
      container.style.setProperty('--effort-center', (index + 0.5) / levels.length * 100 + '%');
      value.textContent = effortName(target.effort, prefs.chinese);
      buttons.forEach((b, i) => {
        b.ariaPressed = String(i === index);
        b.tabIndex = i === index ? 0 : -1;
      });
    }
    select(Math.max(0, levels.indexOf(target.effort)));
    motion.show(visible);

    function drag(e) {
      select(...motion.locate(e.clientX, style === 'slider' || style === 'capsule'));
    }
    if (style === 'classic' || levels.length === 1) return;
    // 拖动时只绘制预览，松手提交一次。失去捕获和取消都恢复原档位。
    let origin, pointer;
    function finish(e, save) {
      if (origin == null || e.pointerId !== pointer) return;
      if (!save) select(origin);
      origin = null;
      thumb.className = 'effort-thumb';
      motion.move(current.index);
      if (save) commit();
    }
    track.onpointerup = e => finish(e, true);
    track.onpointercancel = track.onlostpointercapture = e => finish(e, false);
    track.onpointerdown = e => {
      if (e.button !== 0 || !e.isPrimary || origin != null) return;
      pointer = e.pointerId;
      origin = current.index;
      track.setPointerCapture(e.pointerId);
      if (style === 'slider' || style === 'capsule') thumb.className = 'effort-thumb dragging';
      drag(e);
    };
    track.onpointermove = e => {
      if (origin != null && e.pointerId === pointer && track.hasPointerCapture(pointer)) drag(e);
    };
  }

  function setStyle(value) {
    if (!value || !Object.hasOwn(effortStyles, value.style)) return;
    if (prefs.style === value.style && prefs.glow === value.glow && prefs.chinese === value.chinese) return;
    prefs = {...value};
    if (model) render(tiers, model.efforts, choice);
  }
  function draw(m, selected) {
    // 原生回执与本地选择一致时保留波形、键盘焦点和过渡动画。
    if (model && model.id === m.id && choice.effort === selected.effort &&
        JSON.stringify(model.efforts) === JSON.stringify(m.efforts)) return;
    model = m;
    choice = {...selected};
    render(tiers, model.efforts, choice);
  }
  function show(value) {
    if (visible === value) return;
    visible = value;
    active?.show(value);
  }
  return {setStyle, draw, show};
}

export function createEffortSettings(panel, label, onStyle) {
  const add = effortElement;
  let prefs;
  function action(parent, id, text, cls, fn) {
    const el = add(parent, 'button', cls, text);
    el.id = id;
    el.onclick = fn;
    return el;
  }
  const live = add(panel, 'div', 'effort-preview');
  const preview = createEffortControl(add(live, 'div', ''), () => {});
  add(live, 'span', 'effort-caption', '实时预览 · 点击或拖动切换');
  const gallery = add(panel, 'div', 'effort-gallery');
  const cards = {};
  for (const [style, [label, hint]] of Object.entries(effortStyles)) {
    const card = action(gallery, 'effortStyle-'+style, '', 'effort-card', () => change({style}));
    card.title = hint;
    add(card, 'i', 'effort-art effort-'+style);
    add(card, 'span', '', label);
    cards[style] = card;
  }
  function toggle(id, label, key) {
    const b = action(panel, id, label, 'effort-toggle', () => change({[key]:!prefs[key]}));
    b.role = 'switch';
    add(b, 'i', '');
    return b;
  }
  const glow = toggle('effortGlow', '底部氛围光', 'glow');
  const chinese = toggle('effortChinese', '思考强度显示中文', 'chinese');
  function setStyle(value) {
    if (!value || !Object.hasOwn(effortStyles, value.style)) return;
    prefs = {...value};
    label.textContent = effortStyles[prefs.style][0];
    preview.setStyle(prefs);
    for (const [key, card] of Object.entries(cards)) card.ariaPressed = String(key === prefs.style);
    glow.ariaChecked = String(prefs.glow);
    chinese.ariaChecked = String(prefs.chinese);
  }
  function change(patch) {
    if (!prefs || Object.entries(patch).every(([k,v]) => prefs[k] === v)) return;
    setStyle({...prefs, ...patch});
    onStyle({...prefs});
  }
  preview.draw({efforts:['low','medium','high','xhigh']}, {effort:'high'});
  return {setStyle, show:preview.show};
}
