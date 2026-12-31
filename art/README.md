# The logos

`cargo run --release --example draw_art` draws the images in [logos](logos) with letters, at nine
sizes, and writes them to `assets/ascii`. [logos.txt](logos.txt) has the list, with the letter and the
colors for each of them. To change a logo, change it here and not in `assets/ascii`.

To add one:

1. Put an SVG file into `logos`. Only filled `<path>` elements are drawn. `data-color="2"` gives a path
   the second color, and `data-grow="0.2"` makes lines thicker that are too thin for letters.
2. Add a line to `logos.txt`.
3. Run the command and look at it at a few sizes.

What is in `assets/ascii` but not in `logos.txt` was made by hand.

## Where they come from

- Most of them are from [Simple Icons](https://simpleicons.org), which is in the public domain (CC0).
  Some were split into parts to have more than one color, or changed a little to be easier to
  recognize as letters.
- `Omarchy` is the [official icon](https://github.com/omacom/omarchy/blob/quattro/icon.png), square by
  square.
- These were drawn for termitype: Amazon, Among Us, Aperture, Black Mesa, CentOS, Docker, Half Life,
  OpenBSD, Pac-Man, Space Invader, those of `Speed`, Triforce, Windows 11 and Windows7.

The logos and names are trademarks of their owners, who have nothing to do with termitype.
