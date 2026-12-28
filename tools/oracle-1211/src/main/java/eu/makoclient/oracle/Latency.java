package eu.makoclient.oracle;

import io.netty.channel.ChannelHandlerContext;
import java.util.concurrent.TimeUnit;

/** Holds every packet for the client back by the scenario's `latency_ms`, in order, as a slow connection would. */
public final class Latency {
	private static volatile int delay;
	private static int waiting;
	private static boolean passing;

	private Latency() {
	}

	static void set(int millis) {
		delay = millis;
	}

	/** Runs on the network thread of the client's connection; true when `deliver` will run later. */
	public static boolean hold(ChannelHandlerContext context, Runnable deliver) {
		if (passing || delay == 0 && waiting == 0) {
			return false;
		}
		waiting++;
		context.executor().schedule(() -> {
			waiting--;
			passing = true;
			try {
				deliver.run();
			} finally {
				passing = false;
			}
		}, delay, TimeUnit.MILLISECONDS);
		return true;
	}
}
