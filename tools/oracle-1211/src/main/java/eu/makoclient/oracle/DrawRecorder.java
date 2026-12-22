package eu.makoclient.oracle;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.WeakHashMap;
import java.util.function.Consumer;
import net.minecraft.client.renderer.entity.state.EntityRenderState;
import net.minecraft.client.renderer.state.CameraRenderState;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;

/**
 * What the client hands to its renderer for every entity that is not alive: each call's render type,
 * light, overlay, tint and the vertices it produces, in blocks from the entity's drawn position.
 */
public final class DrawRecorder {
	private static final Map<EntityRenderState, Integer> IDS = new WeakHashMap<>();
	private static final Map<Integer, Map<String, Object>> FRAMES = new TreeMap<>();
	private static boolean on;
	private static List<Map<String, Object>> calls;
	private static double offsetX;
	private static double offsetY;
	private static double offsetZ;

	private DrawRecorder() {
	}

	static void start(boolean record) {
		on = record;
		FRAMES.clear();
		calls = null;
	}

	public static void extracted(Entity entity, EntityRenderState state) {
		if (on && !(entity instanceof LivingEntity)) {
			IDS.put(state, entity.getId());
		}
	}

	public static void begin(EntityRenderState state, CameraRenderState camera, double x, double y, double z) {
		Integer id = on ? IDS.get(state) : null;
		if (id == null) {
			return;
		}
		calls = new ArrayList<>();
		offsetX = x;
		offsetY = y;
		offsetZ = z;
		Map<String, Object> frame = new TreeMap<>();
		frame.put("id", id);
		frame.put("type", BuiltInRegistries.ENTITY_TYPE.getKey(state.entityType).toString());
		frame.put("age", round(state.ageInTicks));
		frame.put("position", List.of(round(state.x), round(state.y), round(state.z)));
		frame.put("from_camera", List.of(round(x), round(y), round(z)));
		frame.put("camera_rotation", List.of(round(camera.orientation.x), round(camera.orientation.y),
				round(camera.orientation.z), round(camera.orientation.w)));
		frame.put("light", state.lightCoords);
		frame.put("shadow_radius", round(state.shadowRadius));
		frame.put("calls", calls);
		FRAMES.put(id, frame);
	}

	public static void end() {
		calls = null;
	}

	public static boolean recording() {
		return calls != null;
	}

	/** One renderer call without vertices of its own (the fire on a burning entity, say). */
	public static void note(String kind, PoseStack pose) {
		Map<String, Object> call = new TreeMap<>();
		call.put("kind", kind);
		call.put("matrix", matrix(pose));
		calls.add(call);
	}

	public static void call(String kind, String type, PoseStack pose, int light, int overlay, int tint,
			Consumer<VertexConsumer> draw) {
		Map<String, Object> call = new TreeMap<>();
		call.put("kind", kind);
		call.put("render_type", type);
		call.put("light", light);
		call.put("overlay", overlay);
		call.put("tint", Integer.toHexString(tint));
		call.put("matrix", matrix(pose));
		Vertices vertices = new Vertices();
		draw.accept(vertices);
		call.put("vertices", vertices.list);
		calls.add(call);
	}

	static List<Map<String, Object>> take() {
		List<Map<String, Object>> taken = new ArrayList<>(FRAMES.values());
		FRAMES.clear();
		return taken;
	}

	private static List<Double> matrix(PoseStack pose) {
		List<Double> out = new ArrayList<>(16);
		for (float value : pose.last().pose().get(new float[16])) {
			out.add(round(value));
		}
		return out;
	}

	private static double round(double value) {
		return Double.isFinite(value) ? Math.round(value * 1e5) / 1e5 : 0.0;
	}

	/** Each vertex as x, y, z, u, v, argb, nx, ny, nz, line width. */
	private static final class Vertices implements VertexConsumer {
		final List<double[]> list = new ArrayList<>();
		private double[] last;

		@Override
		public VertexConsumer addVertex(float x, float y, float z) {
			last = new double[] {round(x - offsetX), round(y - offsetY), round(z - offsetZ), 0, 0, -1, 0, 0, 0, 0};
			list.add(last);
			return this;
		}

		@Override
		public VertexConsumer setColor(int r, int g, int b, int a) {
			return setColor(a << 24 | r << 16 | g << 8 | b);
		}

		@Override
		public VertexConsumer setColor(int argb) {
			last[5] = argb;
			return this;
		}

		@Override
		public VertexConsumer setUv(float u, float v) {
			last[3] = round(u);
			last[4] = round(v);
			return this;
		}

		@Override
		public VertexConsumer setUv1(int u, int v) {
			return this;
		}

		@Override
		public VertexConsumer setUv2(int u, int v) {
			return this;
		}

		@Override
		public VertexConsumer setNormal(float x, float y, float z) {
			last[6] = round(x);
			last[7] = round(y);
			last[8] = round(z);
			return this;
		}

		@Override
		public VertexConsumer setLineWidth(float width) {
			last[9] = round(width);
			return this;
		}
	}
}
