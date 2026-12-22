extends SceneTree
## Renders every `<src>/*.gdshaderinc` fabric on the 128x64 golden grid (README.md)
## into `<out>/<name>.godot.png`, and compiles each one inside a spatial shader
## the way the room's toon_garment template does, so a spatial-only error shows.
## Args after `--`: <src dir> <out dir>.

const GRID := """
void fragment() {
	vec2 p = floor(UV * vec2(128.0, 64.0));
	float i = mod(p.x, 64.0);
	float j = p.y;
	vec2 uv = (vec2(i, j) + 0.5) * 0.125;
	vec2 puv = (vec2(i, j) + 0.5) / 64.0;
	float side = i >= 48.0 ? 1.0 : 0.0;
	float cat = j >= 48.0 ? 1.0 : 0.0;
	if (p.x < 64.0) {
		COLOR = mew_fabric_color(uv, puv, 0.0, side, cat);
	} else {
		float h = mew_fabric_relief(uv, puv, 0.0, side, cat);
		COLOR = vec4(h, h, h, 1.0);
	}
}
"""

const SPATIAL := """
void fragment() {
	vec4 c = mew_fabric_color(UV, UV2, COLOR.r * 255.0, FRONT_FACING ? 0.0 : 1.0, 0.0);
	ALBEDO = c.rgb * (0.5 + 0.5 * mew_fabric_relief(UV, UV2, COLOR.r * 255.0, FRONT_FACING ? 0.0 : 1.0, 0.0));
}
"""


func _initialize() -> void:
	_run.call_deferred()


func _run() -> void:
	var args := OS.get_cmdline_user_args()
	var src: String = args[0]
	var out: String = args[1]
	print("adapter: ", RenderingServer.get_video_adapter_name(), " / ", RenderingServer.get_current_rendering_driver_name())
	var names := Array(DirAccess.get_files_at(src)).filter(func(f): return f.ends_with(".gdshaderinc"))
	names.sort()

	var vp := SubViewport.new()
	vp.size = Vector2i(128, 64)
	vp.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	var rect := ColorRect.new()
	rect.size = Vector2(128, 64)
	vp.add_child(rect)

	var vp3 := SubViewport.new()
	vp3.size = Vector2i(64, 64)
	vp3.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	var cam := Camera3D.new()
	cam.position = Vector3(0, 0, 2)
	vp3.add_child(cam)
	var quad := MeshInstance3D.new()
	quad.mesh = QuadMesh.new()
	vp3.add_child(quad)

	root.add_child(vp)
	root.add_child(vp3)

	for f in names:
		var text := FileAccess.get_file_as_string(src.path_join(f))
		var flat := Shader.new()
		flat.code = "shader_type canvas_item;\n" + text + GRID
		var mat := ShaderMaterial.new()
		mat.shader = flat
		rect.material = mat
		var garment := Shader.new()
		garment.code = "shader_type spatial;\nrender_mode unshaded, cull_disabled;\n" + text + SPATIAL
		var mat3 := ShaderMaterial.new()
		mat3.shader = garment
		quad.material_override = mat3
		# Two drawn frames: the first after the material swap may still show the previous one.
		await RenderingServer.frame_post_draw
		await RenderingServer.frame_post_draw
		var img := vp.get_texture().get_image()
		img.convert(Image.FORMAT_RGBA8)
		var png := out.path_join(f.get_basename() + ".godot.png")
		var err := img.save_png(png)
		if err != OK:
			push_error("save %s: %s" % [png, error_string(err)])
			quit(1)
			return
		print("wrote ", png)
	quit(0)
