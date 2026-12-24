using Windows.Foundation;
using Windows.UI;
using Windows.UI.Xaml;
using Windows.UI.Xaml.Controls;
using Windows.UI.Xaml.Media;
using Windows.UI.Xaml.Shapes;

namespace HaylouN55Widget
{
    /// Desenho de um fone nas medidas da logo (78 x 128). A parte branca é a bateria. Igual a src/stage.rs.
    sealed class Bud
    {
        public readonly Canvas View = new Canvas { Width = 78, Height = 128 };
        readonly RectangleGeometry fullBody = new RectangleGeometry(), fullTip = new RectangleGeometry();
        readonly Ellipse ring;

        public Bud(bool right)
        {
            var white = new SolidColorBrush(Colors.White);
            View.Children.Add(Body(white, 0.36, null));
            View.Children.Add(Body(white, 1, fullBody));
            ring = Circle(60, 30, 18.5, white);
            View.Children.Add(ring);
            View.Children.Add(Layer(0.36, null, Circle(60, 30, 14, white)));
            View.Children.Add(Layer(1, fullTip, Circle(60, 30, 14, white)));
            View.Children.Add(Circle(19, 103, 5, new SolidColorBrush(Color.FromArgb(255, 0x00, 0x78, 0xD4))));
            if (right) View.RenderTransform = new ScaleTransform { ScaleX = -1, CenterX = 39 };
            Level(0);
        }

        /// Bateria de 0 a 100: mostra o branco só até essa altura.
        public void Level(int v)
        {
            double top = 126 - 126 * v / 100.0;
            fullBody.Rect = fullTip.Rect = new Rect(0, top, 90, 140 - top);
        }

        /// Cor atrás do fone (recorta a ponta de silicone do corpo).
        public void Back(Brush b) => ring.Fill = b;

        static Canvas Body(Brush fill, double opacity, Geometry clip)
        {
            var stem = new Rectangle { Width = 26, Height = 96, RadiusX = 13, RadiusY = 13, Fill = fill };
            Canvas.SetLeft(stem, 6);
            Canvas.SetTop(stem, 30);
            return Layer(opacity, clip, stem, Circle(35, 34, 32, fill));
        }

        static Canvas Layer(double opacity, Geometry clip, params UIElement[] shapes)
        {
            var c = new Canvas { Width = 78, Height = 128, Opacity = opacity };
            if (clip != null) c.Clip = (RectangleGeometry)clip;
            foreach (var s in shapes) c.Children.Add(s);
            return c;
        }

        static Ellipse Circle(double x, double y, double r, Brush fill)
        {
            var e = new Ellipse { Width = 2 * r, Height = 2 * r, Fill = fill };
            Canvas.SetLeft(e, x - r);
            Canvas.SetTop(e, y - r);
            return e;
        }
    }
}
