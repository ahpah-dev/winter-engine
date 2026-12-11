//! Standalone single-file HTML5 Web game exporter (`winter export` / `winter_export_web`).
use crate::scene::Project;
use std::path::Path;

pub fn export_web_html(proj: &Project) -> Result<String, String> {
    let proj_json = serde_json::to_string(proj).map_err(|e| e.to_string())?;
    let safe_json = proj_json.replace("</script>", "<\\/script>");
    let title = proj.name.replace('<', "&lt;").replace('>', "&gt;");

    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>{title} — Winter Engine</title>
<style>
  html,body{{margin:0;height:100%;background:#070a0f;color:#eef4fc;font-family:system-ui,-apple-system,Segoe UI,sans-serif;overflow:hidden;display:flex;align-items:center;justify-content:center}}
  canvas{{display:block;width:100vw;height:100vh;object-fit:contain;background:#090d14}}
  #badge{{position:fixed;right:14px;bottom:12px;font-size:11px;color:#8a9ab0;background:rgba(12,17,26,.78);border:1px solid #1b2432;padding:5px 10px;border-radius:999px;pointer-events:none}}
</style>
</head>
<body>
<canvas id="c"></canvas>
<div id="badge">Built with Winter Engine · WASD / Arrows · Space</div>
<script>
const PROJECT = {safe_json};
const canvas = document.getElementById('c');
const ctx = canvas.getContext('2d');
let W = 960, H = 540;
function resize(){{ W = canvas.width = window.innerWidth; H = canvas.height = window.innerHeight; }}
window.addEventListener('resize', resize); resize();

const keys = new Set(), prevKeys = new Set();
const normKey = k => ({{' ':'space','arrowup':'up','arrowdown':'down','arrowleft':'left','arrowright':'right'}}[k.toLowerCase()] || k.toLowerCase());
window.addEventListener('keydown', e => {{ const k = normKey(e.key); keys.add(k); if(['space','up','down','left','right'].includes(k)) e.preventDefault(); }});
window.addEventListener('keyup', e => keys.delete(normKey(e.key)));

const audioCtx = window.AudioContext ? new AudioContext() : null;
function playSfx(preset){{
  if(!audioCtx) return;
  if(audioCtx.state==='suspended') audioCtx.resume();
  const o = audioCtx.createOscillator(), g = audioCtx.createGain(), now = audioCtx.currentTime;
  o.connect(g); g.connect(audioCtx.destination);
  if(preset==='jump'){{ o.frequency.setValueAtTime(220,now); o.frequency.exponentialRampToValueAtTime(640,now+0.18); g.gain.setValueAtTime(0.18,now); g.gain.exponentialRampToValueAtTime(0.001,now+0.2); o.start(now); o.stop(now+0.21); }}
  else if(preset==='coin'||preset==='win'){{ o.frequency.setValueAtTime(988,now); o.frequency.setValueAtTime(1318,now+0.08); g.gain.setValueAtTime(0.16,now); g.gain.exponentialRampToValueAtTime(0.001,now+0.26); o.start(now); o.stop(now+0.27); }}
  else{{ o.type='sawtooth'; o.frequency.setValueAtTime(preset==='hit'?140:520,now); o.frequency.exponentialRampToValueAtTime(90,now+0.15); g.gain.setValueAtTime(0.15,now); g.gain.exponentialRampToValueAtTime(0.001,now+0.16); o.start(now); o.stop(now+0.17); }}
}}

const nodes = PROJECT.nodes.map(n => JSON.parse(JSON.stringify(n)));
const is2D = PROJECT.mode === 'mode2_d';
const vars = {{ score: 0, alive: true, hits: 0 }};
let particles = [], time = 0;

function findNode(id){{ return nodes.find(n => n.id === id || n.name.toLowerCase() === id.toLowerCase()); }}
function axis(a,b){{ return (keys.has(b)?1:0)-(keys.has(a)?1:0); }}
function justPressed(k){{ return keys.has(k) && !prevKeys.has(k); }}
function rgba(c, mul=1){{ return `rgba(${{Math.min(255,Math.round(c.r*255*mul))}},${{Math.min(255,Math.round(c.g*255*mul))}},${{Math.min(255,Math.round(c.b*255*mul))}},${{c.a??1}})`; }}

function burst(pos, col, n=14){{
  for(let i=0;i<n;i++){{
    const a=Math.random()*Math.PI*2, s=1.5+Math.random()*3;
    particles.push({{x:pos.x,y:pos.y,z:pos.z,vx:Math.cos(a)*s*(is2D?45:1),vy:is2D?Math.sin(a)*s*45:Math.random()*3+1,vz:Math.sin(a)*s,col,age:0,life:0.65}});
  }}
}}

function step(dt){{
  time += dt;
  const player = findNode('player');
  if(player && vars.alive){{
    const ix = Math.max(-1, Math.min(1, axis('a','d') + axis('left','right')));
    const iy = Math.max(-1, Math.min(1, axis('w','s') + axis('up','down')));
    if(is2D){{
      player.position.x = Math.max(-W*0.44, Math.min(W*0.44, player.position.x + ix*300*dt));
      player.position.y = Math.max(-H*0.44, Math.min(H*0.44, player.position.y + iy*300*dt));
    }} else {{
      const spd = (player.script_vars && player.script_vars.speed) || 7.8;
      const jmp = (player.script_vars && player.script_vars.jump_force) || 11.4;
      player.physics.velocity.x = ix * spd;
      player.physics.velocity.z = iy * spd;
      if(justPressed('space') && Math.abs(player.physics.velocity.y) < 0.25){{
        player.physics.velocity.y = jmp; playSfx('jump'); burst(player.position, {{r:.85,g:.95,b:1,a:1}}, 10);
      }}
      const cam = findNode('main_camera');
      if(cam){{
        cam.position.x += (player.position.x - cam.position.x)*0.14;
        cam.position.y += (player.position.y + 4.6 - cam.position.y)*0.14;
        cam.position.z += (player.position.z + 9.6 - cam.position.z)*0.14;
      }}
    }}
  }}
  for(const n of nodes){{
    if(n.tags && n.tags.includes('collectible') && !is2D) n.rotation.y += 95*dt;
    if(n.id === 'meteor' && is2D){{ n.position.y += 150*dt; if(n.position.y > H*0.52){{ n.position.y = -H*0.52; n.position.x = (Math.random()-0.5)*W*0.75; }} }}
    if(!n.physics || !n.physics.enabled || n.physics.is_static || is2D) continue;
    n.physics.velocity.y += (PROJECT.world.gravity ?? -22) * n.physics.gravity_scale * dt;
    n.position.x += n.physics.velocity.x * dt;
    n.position.y += n.physics.velocity.y * dt;
    n.position.z += n.physics.velocity.z * dt;
    const fy = PROJECT.world.floor_y ?? 0;
    const hh = Math.abs(n.scale.y)*0.5;
    if(n.position.y - hh < fy){{ n.position.y = fy + hh; n.physics.velocity.y = 0; }}
  }}
  if(player){{
    for(let i=nodes.length-1;i>=0;i--){{
      const o = nodes[i];
      if(o===player || !o.visible || !o.physics || !o.physics.enabled) continue;
      const hx = (Math.abs(player.scale.x)+Math.abs(o.scale.x))*0.5;
      const hy = (Math.abs(player.scale.y)+Math.abs(o.scale.y))*0.5;
      const hz = is2D ? 999 : (Math.abs(player.scale.z)+Math.abs(o.scale.z))*0.5;
      if(Math.abs(player.position.x-o.position.x)<hx && Math.abs(player.position.y-o.position.y)<hy && Math.abs(player.position.z-o.position.z)<hz){{
        if(o.tags && o.tags.includes('collectible')){{
          burst(o.position, o.color, 18); playSfx('coin'); vars.score += is2D ? 10 : 1;
          if(is2D){{ o.position.x=(Math.random()-0.5)*W*0.7; o.position.y=(Math.random()-0.5)*H*0.6; }}
          else nodes.splice(i,1);
        }} else if(o.tags && o.tags.includes('hazard')){{
          vars.alive = false; playSfx('hit'); burst(player.position, o.color, 24);
        }} else if(o.physics.is_static && !is2D){{
          const oy = hy - Math.abs(player.position.y-o.position.y);
          if(player.position.y >= o.position.y){{ player.position.y += oy; if(player.physics.velocity.y<0) player.physics.velocity.y=0; }}
        }}
      }}
    }}
  }}
  particles.forEach(p=>{{ p.age+=dt; p.x+=p.vx*dt; p.y+=p.vy*dt; p.z+=p.vz*dt; }});
  particles = particles.filter(p=>p.age<p.life);
  prevKeys.clear(); keys.forEach(k=>prevKeys.add(k));
}}

function render(){{
  const g = ctx.createLinearGradient(0,0,0,H);
  g.addColorStop(0, rgba(PROJECT.world.sky_top));
  g.addColorStop(1, rgba(PROJECT.world.sky_bottom));
  ctx.fillStyle = g; ctx.fillRect(0,0,W,H);

  if(is2D){{
    for(const n of nodes){{
      if(!n.visible) continue;
      const sx = W/2 + n.position.x, sy = H/2 + n.position.y;
      ctx.fillStyle = rgba(n.color);
      if(n.kind==='Rect2D'||n.kind==='Sprite2D'){{
        ctx.beginPath(); ctx.roundRect(sx-n.scale.x/2, sy-n.scale.y/2, n.scale.x, n.scale.y, n.corner_radius||6); ctx.fill();
      }} else if(n.kind==='Circle2D'){{
        ctx.beginPath(); ctx.arc(sx, sy, Math.abs(n.scale.x)/2, 0, Math.PI*2); ctx.fill();
      }} else if(n.kind==='Text2D'){{
        ctx.font = `${{n.font_size||20}}px system-ui`; ctx.fillText(n.text||'', sx, sy);
      }}
    }}
    for(const p of particles){{ ctx.fillStyle = rgba(p.col); ctx.beginPath(); ctx.arc(W/2+p.x, H/2+p.y, 4*(1-p.age/p.life), 0, Math.PI*2); ctx.fill(); }}
  }} else {{
    const cam = findNode('main_camera') || {{position:{{x:0,y:5.5,z:11.5}},rotation:{{x:-18,y:0,z:0}},fov_deg:55}};
    const focal = (H*0.5)/Math.tan(((cam.fov_deg||55)*Math.PI/180)*0.5);
    const pitch = (cam.rotation.x||-18)*Math.PI/180, cp=Math.cos(pitch), sp=Math.sin(pitch);
    const proj = (x,y,z) => {{
      const dx=x-cam.position.x, dy=y-cam.position.y, dz=z-cam.position.z;
      const ry = dy*cp - dz*sp, rz = dy*sp + dz*cp;
      const depth = -rz;
      if(depth < 0.25) return null;
      return [W/2 + (dx/depth)*focal, H/2 - (ry/depth)*focal, depth];
    }};
    const sorted = nodes.filter(n=>n.visible && n.kind==='Mesh3D').map(n=>{{
      const dx=n.position.x-cam.position.x, dy=n.position.y-cam.position.y, dz=n.position.z-cam.position.z;
      return {{n, d: dx*dx+dy*dy+dz*dz}};
    }}).sort((a,b)=>b.d-a.d);
    for(const {{n}} of sorted){{
      const p = proj(n.position.x, n.position.y, n.position.z); if(!p) continue;
      const rw = Math.abs(n.scale.x)*focal/p[2], rh = Math.abs(n.scale.y)*focal/p[2];
      ctx.fillStyle = rgba(n.color, 1.05);
      if(n.mesh==='sphere'||n.mesh==='capsule'){{ ctx.beginPath(); ctx.ellipse(p[0],p[1],Math.max(4,rw*0.5),Math.max(4,rh*0.5),0,0,Math.PI*2); ctx.fill(); }}
      else if(n.mesh==='cone'||n.mesh==='tree'){{ ctx.beginPath(); ctx.moveTo(p[0],p[1]-rh*0.55); ctx.lineTo(p[0]-rw*0.5,p[1]+rh*0.45); ctx.lineTo(p[0]+rw*0.5,p[1]+rh*0.45); ctx.closePath(); ctx.fill(); }}
      else {{ ctx.fillRect(p[0]-rw/2, p[1]-rh/2, rw, rh); ctx.strokeStyle='rgba(255,255,255,0.12)'; ctx.strokeRect(p[0]-rw/2, p[1]-rh/2, rw, rh); }}
    }}
    for(const pt of particles){{ const p=proj(pt.x,pt.y,pt.z); if(p){{ ctx.fillStyle=rgba(pt.col); ctx.beginPath(); ctx.arc(p[0],p[1],Math.max(2,14/p[2]),0,Math.PI*2); ctx.fill(); }} }}
  }}

  const hud = vars.alive ? `${{PROJECT.name.toUpperCase()}}  |  Score: ${{vars.score}}` : `GAME OVER  |  Score: ${{vars.score}}  |  Refresh to retry`;
  ctx.fillStyle = 'rgba(7,10,15,0.78)'; ctx.beginPath(); ctx.roundRect(14,14,hud.length*7.4+24,28,7); ctx.fill();
  ctx.fillStyle = '#eef4fc'; ctx.font = '13px system-ui'; ctx.fillText(hud, 26, 33);
}}

let last = performance.now();
function loop(now){{
  const dt = Math.min(0.05, (now-last)/1000); last = now;
  step(dt); render(); requestAnimationFrame(loop);
}}
requestAnimationFrame(loop);
</script>
</body>
</html>
"#
    );
    Ok(html)
}

pub fn write_web_export(proj: &Project, out_path: &Path) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
    }
    let html = export_web_html(proj)?;
    std::fs::write(out_path, html).map_err(|e| format!("{}: {e}", out_path.display()))
}
