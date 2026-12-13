import unittest

from nl_html_view import png

from .pngread import read


class Png(unittest.TestCase):
    def test_bgra_comes_out_rgb_row_by_row(self) -> None:
        # Two pixels a row, B G R A each, and four bytes of padding a row.
        red, blue = b"\x00\x00\xff\xff", b"\xff\x00\x00\xff"
        pixels = red + blue + b"\x00" * 4 + blue + red + b"\x00" * 4
        image = read(png.from_bgra(pixels, 2, 2, 12))
        self.assertEqual((image.width, image.height), (2, 2))
        self.assertEqual(image.pixel(0, 0), (255, 0, 0))
        self.assertEqual(image.pixel(1, 0), (0, 0, 255))
        self.assertEqual(image.pixel(0, 1), (0, 0, 255))
        self.assertEqual(image.pixel(1, 1), (255, 0, 0))


if __name__ == "__main__":
    unittest.main()
