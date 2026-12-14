use glam::Vec3;
use engine_render::Hud2d;
use crate::bots::Bot;
use crate::explosives::ExplosivesSystem;
use crate::player::LocalPlayer;
use crate::state::{MatchState, RoundPhase};

#[allow(clippy::too_many_arguments)]
pub fn build_hud(
    hud: &mut Hud2d,
    size: (u32, u32),
    player: &LocalPlayer,
    bots: &[Bot],
    match_state: &MatchState,
    explosives: &ExplosivesSystem,
    time_of_day: f32,
    snow_intensity: f32,
    fxaa_on: bool,
    cursor_locked: bool,
) {
    hud.clear();
    let w = size.0 as f32;
    let h = size.1 as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;

    // 1. Dynamic CS Crosshair (or AWP Scope overlay)
    if player.scoped {
        hud.push_rect(0.0, cy - 1.0, w, 2.0, [0.05, 0.05, 0.05, 0.9]);
        hud.push_rect(cx - 1.0, 0.0, 2.0, h, [0.05, 0.05, 0.05, 0.9]);
        hud.push_rect(cx - 3.0, cy - 3.0, 6.0, 6.0, [1.0, 0.15, 0.15, 0.95]);
    } else {
        let speed = Vec3::new(player.controller.vel.x, 0.0, player.controller.vel.z).length();
        let spread_px = 5.0 + speed * 2.2 + player.recoil_pitch * 260.0;
        let len = 8.0;
        let col = [0.2, 1.0, 0.35, 0.92];
        hud.push_rect(cx - spread_px - len, cy - 1.0, len, 2.0, col);
        hud.push_rect(cx + spread_px, cy - 1.0, len, 2.0, col);
        hud.push_rect(cx - 1.0, cy - spread_px - len, 2.0, len, col);
        hud.push_rect(cx - 1.0, cy + spread_px, 2.0, len, col);
    }

    // 2. Hitmarker Feedback (White body, Crimson/Gold double-tick headshot, Kill flash)
    if let Some(hm) = player.hitmarker {
        let alpha = (hm.timer / 0.24).clamp(0.0, 1.0);
        let col = if hm.killed || hm.headshot {
            [1.0, 0.18, 0.15, alpha]
        } else if hm.armored {
            [0.65, 0.85, 1.0, alpha]
        } else {
            [1.0, 1.0, 1.0, alpha]
        };
        let d0 = 6.0;
        let d1 = if hm.headshot { 16.0 } else { 13.0 };
        let thick = if hm.killed { 3.2 } else { 2.2 };
        hud.push_line(cx - d0, cy - d0, cx - d1, cy - d1, thick, col);
        hud.push_line(cx + d0, cy - d0, cx + d1, cy - d1, thick, col);
        hud.push_line(cx - d0, cy + d0, cx - d1, cy + d1, thick, col);
        hud.push_line(cx + d0, cy + d0, cx + d1, cy + d1, thick, col);
        if hm.headshot {
            hud.push_text(cx - 42.0, cy + 26.0, 2.0, if hm.killed { "HEADSHOT!" } else { "DINK!" }, col);
        } else if hm.killed {
            hud.push_text(cx - 24.0, cy + 26.0, 2.0, "KILL", col);
        }
    }

    // 3. Directional Incoming Damage Arcs
    let fwd = player.forward();
    let right = player.right();
    for dmg in &player.damage_arcs {
        let to_src = (dmg.source_pos - player.controller.pos).normalize_or_zero();
        let angle = to_src.dot(right).atan2(to_src.dot(fwd));
        let r = 82.0;
        let px = cx + angle.sin() * r;
        let py = cy - angle.cos() * r;
        let a = (dmg.timer / 1.4).clamp(0.0, 1.0);
        hud.push_rect(px - 10.0, py - 10.0, 20.0, 20.0, [1.0, 0.1, 0.1, a * 0.85]);
    }

    // 4. Top Match Bar (CT vs T Score & Timer)
    hud.push_rect(cx - 110.0, 12.0, 220.0, 38.0, [0.05, 0.07, 0.10, 0.72]);
    hud.push_text(cx - 96.0, 22.0, 2.5, &format!("CT {}", match_state.ct_score), [0.4, 0.75, 1.0, 1.0]);
    let secs = match_state.timer as u32;
    hud.push_text(cx - 26.0, 22.0, 2.5, &format!("{:02}:{:02}", secs / 60, secs % 60), [1.0, 1.0, 1.0, 1.0]);
    hud.push_text(cx + 46.0, 22.0, 2.5, &format!("T {}", match_state.t_score), [1.0, 0.45, 0.3, 1.0]);

    if let Some(c4) = &explosives.planted_c4 {
        hud.push_rect(cx - 88.0, 56.0, 176.0, 26.0, [0.55, 0.08, 0.08, 0.85]);
        hud.push_text(cx - 72.0, 62.0, 2.2, &format!("C4 ARMED {:.1}", c4.timer), [1.0, 0.9, 0.2, 1.0]);
    }

    if match_state.phase == RoundPhase::RoundEnd {
        hud.push_rect(cx - 190.0, cy - 110.0, 380.0, 42.0, [0.05, 0.07, 0.10, 0.82]);
        hud.push_text(cx - 165.0, cy - 98.0, 2.5, &match_state.status_banner, [1.0, 0.9, 0.3, 1.0]);
    }

    // 5. Mini-Radar (Top-Left)
    let r_size = 136.0;
    let rx = 18.0;
    let ry = 18.0;
    hud.push_rect(rx, ry, r_size, r_size, [0.04, 0.06, 0.09, 0.75]);
    hud.push_rect(rx + r_size * 0.5 - 3.0, ry + r_size * 0.5 - 3.0, 6.0, 6.0, [0.2, 1.0, 0.4, 1.0]);
    for bot in bots {
        if !bot.alive {
            continue;
        }
        let rel = (bot.pos - player.controller.pos) * 2.1;
        let bx = (rx + r_size * 0.5 + rel.x).clamp(rx + 4.0, rx + r_size - 6.0);
        let by = (ry + r_size * 0.5 + rel.z).clamp(ry + 4.0, ry + r_size - 6.0);
        hud.push_rect(bx - 2.5, by - 2.5, 5.0, 5.0, [1.0, 0.25, 0.2, 0.95]);
    }
    hud.push_text(rx + 6.0, ry + r_size + 6.0, 1.8, &match_state.map_name, [0.8, 0.9, 1.0, 0.9]);

    // 6. Engine Telemetry & Controls (Top-Right)
    let env_txt = format!(
        "TOD {:02.0}:00  SNOW {:.0}%  FXAA {}",
        time_of_day,
        snow_intensity * 100.0,
        if fxaa_on { "ON" } else { "OFF" }
    );
    hud.push_rect(w - 310.0, 16.0, 294.0, 44.0, [0.04, 0.06, 0.09, 0.65]);
    hud.push_text(w - 300.0, 22.0, 1.7, &env_txt, [0.75, 0.92, 1.0, 0.95]);
    hud.push_text(w - 300.0, 40.0, 1.45, "[V]CAM [F1]SKY [F2]SNOW [B]BUY", [0.7, 0.75, 0.82, 0.9]);

    // Killfeed below telemetry
    for (idx, (msg, ttl)) in match_state.killfeed.iter().enumerate() {
        let a = (*ttl).min(1.0);
        hud.push_rect(w - 280.0, 70.0 + idx as f32 * 24.0, 264.0, 20.0, [0.05, 0.05, 0.08, a * 0.65]);
        hud.push_text(w - 272.0, 74.0 + idx as f32 * 24.0, 1.6, msg, [1.0, 0.88, 0.6, a]);
    }

    // 7. Bottom-Left HP, Armor, Money
    hud.push_rect(18.0, h - 72.0, 270.0, 54.0, [0.04, 0.06, 0.09, 0.78]);
    hud.push_text(30.0, h - 56.0, 3.0, &format!("HP {:3.0}", player.hp), [0.3, 1.0, 0.5, 1.0]);
    hud.push_text(155.0, h - 56.0, 2.5, &format!("AR {:3.0}", player.armor), [0.45, 0.8, 1.0, 1.0]);
    hud.push_text(30.0, h - 98.0, 2.5, &format!("${}", player.money), [0.45, 0.95, 0.4, 1.0]);

    // 8. Bottom-Right Weapon & Ammo
    hud.push_rect(w - 250.0, h - 72.0, 232.0, 54.0, [0.04, 0.06, 0.09, 0.78]);
    if let Some(weap) = player.active_weapon() {
        let spec = weap.kind.spec();
        hud.push_text(w - 236.0, h - 62.0, 2.0, spec.name, [0.95, 0.9, 0.65, 1.0]);
        if weap.reload_timer > 0.0 {
            hud.push_text(w - 236.0, h - 38.0, 2.2, "RELOADING...", [1.0, 0.5, 0.25, 1.0]);
        } else if spec.mag_size > 0 {
            hud.push_text(w - 236.0, h - 38.0, 2.5, &format!("{}/{}", weap.ammo_in_mag, weap.reserve), [1.0, 1.0, 1.0, 1.0]);
        }
    }

    // 9. Buy Menu Overlay [B]
    if match_state.buy_menu_open {
        hud.push_rect(cx - 210.0, cy - 165.0, 420.0, 325.0, [0.05, 0.08, 0.12, 0.90]);
        hud.push_text(cx - 190.0, cy - 148.0, 2.4, "BUY MENU [B TO CLOSE]", [1.0, 0.85, 0.3, 1.0]);
        let items = [
            "[1] AK-47        $2700",
            "[2] M4A4         $3100",
            "[3] AWP          $4750",
            "[4] DEAGLE       $700",
            "[5] HE GRENADE   $300",
            "[6] SMOKE        $300",
            "[7] FLASHBANG    $200",
            "[8] MP9 SMG      $1250",
            "[9] SHOTGUN      $1850",
        ];
        for (i, line) in items.iter().enumerate() {
            hud.push_text(cx - 180.0, cy - 106.0 + i as f32 * 28.0, 2.0, line, [0.9, 0.95, 1.0, 1.0]);
        }
    } else if !cursor_locked {
        hud.push_rect(cx - 170.0, cy + 48.0, 340.0, 34.0, [0.05, 0.07, 0.10, 0.85]);
        hud.push_text(cx - 150.0, cy + 56.0, 2.0, "CLICK WINDOW TO LOCK MOUSE", [1.0, 0.9, 0.4, 1.0]);
    }
    if player.bullet_time_blend > 0.05 {
        let a = player.bullet_time_blend.clamp(0.0, 1.0);
        hud.push_rect(cx - 118.0, 44.0, 236.0, 22.0, [0.18, 0.04, 0.03, 0.82 * a]);
        hud.push_text(cx - 102.0, 49.0, 1.7, "BULLET TIME  0.1x [TAB]", [1.0, 0.55, 0.25, a]);
    }
}
