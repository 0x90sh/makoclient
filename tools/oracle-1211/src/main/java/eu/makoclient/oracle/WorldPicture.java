package eu.makoclient.oracle;

import java.awt.image.BufferedImage;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

/** The picture of a world that a scenario puts into the world list. */
final class WorldPicture {
	private static final int[] QUARTERS = {0xffe02020, 0xff20c020, 0xff2040e0, 0xffe0e020};

	private WorldPicture() {
	}

	/** Four coloured quarters with a white pixel in the middle of each; no picture without a size. */
	static void put(Path file, int[] size) throws IOException {
		if (size == null) {
			Files.deleteIfExists(file);
			return;
		}
		if (size.length != 2) {
			Files.write(file, new byte[] {1, 2, 3});
			return;
		}
		int width = size[0];
		int height = size[1];
		BufferedImage image = new BufferedImage(width, height, BufferedImage.TYPE_INT_ARGB);
		for (int y = 0; y < height; y++) {
			for (int x = 0; x < width; x++) {
				boolean middle = x % (width / 2) == width / 4 && y % (height / 2) == height / 4;
				int quarter = (x < width / 2 ? 0 : 1) + (y < height / 2 ? 0 : 2);
				image.setRGB(x, y, middle ? 0xffffffff : QUARTERS[quarter]);
			}
		}
		javax.imageio.ImageIO.write(image, "png", file.toFile());
	}
}
