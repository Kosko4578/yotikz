//! The longer explanations the menu's "?" shows, for the options whose one line
//! ([`super::Setting::about`]) only names them: what the thing is and what to look at.

/// The explanation of option `key`; none where its own line says enough.
pub fn help(key: &str) -> Option<&'static str> {
    HELP.iter().find(|(k, _)| *k == key).map(|&(_, text)| text)
}

const HELP: &[(&str, &str)] = &[
    ("resolution", "The size of the final picture, normally your screen's. Larger is sharper and heavier for the graphics card. The size the game is really drawn at is a part of it, set by the upscaler's mode."),
    ("frame_rate", "The most frames a second the game aims for. A cap the PC can hold all the time feels smoother than a higher one it keeps missing."),
    ("upscaler", "Draws the game at a smaller size, then rebuilds a sharp picture at your screen's size: a large gain in speed for a small loss of detail. DLSS is for NVIDIA RTX cards, FSR for any card. Off uses the game's own."),
    ("upscaler_mode", "How small the game is drawn before the upscaler enlarges it. Auto asks the same work of the card whatever the size of your screen; auto light asks less, for a smaller card, auto high twice as much, for a strong one. Quality looks best; balanced, performance and ultra performance are each lighter and softer."),
    ("dlss_model", "Which of NVIDIA's models rebuilds the picture. Sharp and sharpest show finer detail and less noise behind moving things. They cost about one frame a second on an RTX 4060, more on RTX 20 and 30 cards. Auto takes the best one for your card and screen. Changes at once: try each on the same view. NVIDIA RTX cards only."),
    ("upscaler_sharpening", "Makes the edges of the upscaled picture crisper. Dark places are left alone, where it would only bring out grain. Too much gives bright outlines."),
    ("frame_generation", "Adds made-up pictures between the game's real ones, so motion looks smoother. It does not make the controls answer faster, and making them takes some of the card's time: the real frame rate goes down a little. Needs DLSS or FSR as the upscaler."),
    ("reflex", "Shortens the delay between your button press and what you see, but costs about a tenth of the frame rate: off unless you want it. Boost also keeps the card at its highest clock, which uses more power. NVIDIA cards only; DLSS frame generation turns it on by itself."),
    ("texture_detail", "Loads less detailed textures to save the graphics card's memory. Leave it on full unless that memory is full (the VRAM row of the F9 panel): full memory makes the game stutter."),
    ("speed_textures", "The game stops sharpening textures while you drive fast, so cars, signs and the road stay blurry until you slow down. Full keeps them sharp. If fast driving stutters on your PC, try 1 level down."),
    ("haze_blur", "The game blurs what lies far away behind the haze. Drawn smaller than your screen, that blur comes out too wide and the distance looks smeared. Auto brings it back to its right size; off keeps the haze without the blur."),
    ("focus_blur", "The game's camera has a focus, like a real one: what is nearer or farther gets blurred. Off keeps the picture sharp at every distance, film scenes too. Auto keeps the game's blur, and turns it off on AMD cards, where the distance stayed blurred."),
    ("light_grain", "In dark places the game's soft light is grainy, most of all just behind what moves. Auto halves that grain; none takes it away, at the risk of soft patches of light. Look at a dark place while you change it."),
    ("scaling_mode", "The size the game is drawn at, as a part of the output's, when neither DLSS nor FSR is on. Smaller is faster and blurrier."),
    ("taa", "Smooths jagged edges and shimmer by mixing several frames. 0 turns it off: sharper, but edges flicker. 1 is the game's own value."),
    ("motion_blur", "Blurs the picture when the camera or an object moves fast. Off keeps movement clear; a matter of taste."),
    ("motion_blur_limit", "How long the blur's trails may get. Lower keeps fast movement clearer. The game's own value is 16."),
    ("gamma", "How bright the dark parts of the picture are. The game's own value is 15."),
    ("sync_interval", "How many screen refreshes each frame stays for. It only counts when the frame-rate cap is 0, so it normally changes nothing."),
    ("directional_shadow_quality", "How fine the shadows cast by the sun are: buildings, trees, people. Lower gives softer or blockier edges."),
    ("global_illumination_quality", "How finely light bouncing off the ground and walls is worked out: it is what lights places the sun does not reach."),
    ("lighting_quality", "How finely lamps, signs and headlights light the scene. Look at it by night or indoors."),
    ("local_shadow_quality", "How fine the shadows cast by lamps and headlights are, mostly seen by night and indoors."),
    ("mirror_quality", "How sharp the picture in mirrors is, in bathrooms and shops for example."),
    ("particle_quality", "How much detail smoke, dust, sparks, fire and rain have."),
    ("reflection_quality", "How clear reflections on cars, windows and wet roads are."),
    ("subsurface_scatter_quality", "How light passes through skin, ears or wax. Seen on faces close up."),
    ("tessellation", "Adds real relief to the ground and to some surfaces by cutting them into more triangles."),
    ("volumetrics_quality", "How fine fog, haze and shafts of light in the air are. Lower can show bands or noise in them."),
    ("water_quality", "How detailed the sea, rivers and pools look."),
    ("async_compute_enabled", "Lets the game run some of its calculations beside the drawing. It is meant for the console's chip; on a PC it can be slower."),
    ("alpha_transmission", "How light shines through leaves and thin cloth when the sun is behind them."),
    ("bvh_quality", "How precise the simplified copy of the world used by ray tracing is. It only counts for ray-traced effects."),
    ("damage_models_enabled", "Shows dents and broken parts on vehicles and objects."),
    ("decal_quality", "How detailed what is laid over surfaces is: road markings, dirt, posters, bullet holes."),
    ("decoration_resolution_shift", "Makes the textures of tattoos and similar decorations smaller. 0 is full size, each step halves it."),
    ("deepsurface_quality", "How well mud, sand and snow keep footprints and tyre tracks."),
    ("directional_screen_space_shadow_quality", "Small extra sun shadows where things touch, such as under grass, stones and clothes."),
    ("fur_display_quality", "How dense and fine animals' fur looks close up."),
    ("grass_lod", "How far away grass stays detailed. Higher shows more grass far off and is heavier; 1 is the normal distance."),
    ("hair_gpu_memory_budget", "How much of the graphics card's memory hair may use."),
    ("hair_simulation_quality", "How naturally hair moves with the wind and the head."),
    ("lod_scale", "How far away objects keep their detailed shape before a simpler one replaces it. Higher shows less popping in the distance and is heavier; 1 is the normal distance."),
    ("tex_lod_scale_global", "How far away all textures stay sharp. Higher is sharper in the distance and fills more of the graphics card's memory; 1 is the normal distance."),
    ("small_cull_threshold", "Leaves out objects that would be tiny on the screen. Higher leaves out more of them: lighter, but small things vanish in the distance."),
    ("max_tex_upgrades_per_frame", "How many textures may become sharper in one frame. Higher sharpens the picture sooner after a fast move, but can cause small stutters."),
    ("texture_streaming_quality", "How detailed the textures loaded while you move through the world are."),
    ("lens_flares_screen_res_div_exponent", "How coarsely the glare of the sun and lamps on the lens is drawn. 0 is full size, each step halves it."),
    ("ped_max_texture_quality", "The sharpest textures the people in the street may use: faces and clothes."),
    ("ped_prop_max_texture_quality", "The sharpest textures of what people carry or wear: bags, hats, glasses."),
    ("pom_quality", "Gives a look of depth to flat surfaces such as bricks, cobbles and gravel."),
    ("rt_directional_shadows", "Sun shadows worked out with ray tracing: more exact, and heavy for the graphics card."),
    ("rt_local_shadows", "Shadows of lamps and headlights worked out with ray tracing: more exact, and heavy for the graphics card. On AMD cards they stay at low."),
    ("shadow_alpha_shadow_quality", "How fine the shadows of see-through things are, such as glass, fences and curtains."),
    ("shadow_alpha_tinted_shadows", "Lets coloured glass cast a coloured shadow."),
    ("shadow_grass_shadows", "The shadows blades of grass cast on the ground."),
    ("shadow_long_shadows", "Keeps the very long shadows of early morning and evening."),
    ("shadow_particle_shadows", "Lets smoke and dust cast shadows."),
    ("shadow_soft_shadows", "Makes a shadow's edge blur with its distance from what casts it, as in real life."),
    ("ssro_sample_count", "How many points are read for reflections and for the dark in corners. More is cleaner and heavier; fewer shows grain."),
    ("transfer_queues_enabled", "Lets the game copy its data to the card beside the drawing. Technical: leave it alone unless you are testing."),
    ("tree_quality", "How detailed trees are, near and far."),
    ("tree_tessellation_enabled", "Rounds off trunks and branches with more triangles."),
    ("imposter_quality", "How good the flat pictures that stand in for far trees and objects look."),
    ("vehicle_lod_bias", "Moves the distance at which vehicles switch to a simpler shape. 0 is the game's own."),
    ("vehicle_max_texture_quality", "The sharpest textures vehicles may use."),
    ("vehicle_hd_count", "How many vehicles near you may be shown in full detail at once."),
    ("volumetrics_lighting_quality", "How finely lamps and the sun light up fog and haze."),
    ("volumetrics_raymarch_resolution_unclamped", "Works out fog and light shafts at a finer size: cleaner, and heavier for the graphics card."),
    ("water_lighting_quality", "How finely light and shine on water are worked out."),
    ("water_reflection_res_x", "The width of the picture reflected in water. Larger is sharper and heavier."),
    ("water_reflection_res_y", "The height of the picture reflected in water. Larger is sharper and heavier."),
    ("water_reflection_ssr", "Adds to water the reflection of what is on the screen. What is off the screen is not reflected this way."),
    ("water_simulation_quality", "How finely the water's movement is worked out: waves, wakes, splashes."),
    ("water_surface_wave_sim_quality", "How finely the small waves on the water's surface are worked out."),
    ("water_tessellation_quality", "How much real relief waves have, by cutting the water into more triangles."),
    ("weapon_max_texture_quality", "The sharpest textures weapons may use."),
];

#[cfg(test)]
mod tests {
    #[test]
    fn every_explanation_is_an_options() {
        for (i, (key, text)) in super::HELP.iter().enumerate() {
            assert!(super::super::SETTINGS.iter().any(|s| s.key == *key), "{key} is no option");
            assert!(!super::HELP[..i].iter().any(|(k, _)| k == key), "{key} is explained twice");
            assert!(text.len() <= 330, "{key}: too long for the bubble");
        }
    }
}
