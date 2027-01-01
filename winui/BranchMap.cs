using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private sealed class BranchMap
    {
        public Grid Viewport { get; } = new() { Background = new SolidColorBrush(Colors.Transparent) };
        public ContentControl Surface { get; }
        public StackPanel Tools { get; }
        public Dictionary<uint, Border> Cards { get; } = [];
        public bool Fitting { get; private set; } = true;
        public double Scale => transform.ScaleX;
        public Point Offset => new(transform.TranslateX, transform.TranslateY);

        private readonly CompositeTransform transform = new();
        private readonly Canvas world = new();
        private readonly SolidColorBrush branchLine = new(), dependencyLine = new();
        private readonly Border empty = RustyUi.Empty("\uE8CE", "Start a map",
            "Use Add for the first idea. Insert adds a child, and Enter adds a sibling.");
        private readonly Button percent = new() { Content = "100%", MinWidth = 64 };
        private readonly bool proof;
        private Snapshot? graph;
        private Point? centerAfterLayout;

        public BranchMap(bool proof = false)
        {
            this.proof = proof;
            world.RenderTransform = transform;
            Viewport.Children.Add(world);
            empty.Visibility = Visibility.Collapsed;
            empty.IsHitTestVisible = false;
            empty.VerticalAlignment = VerticalAlignment.Center;
            empty.MaxWidth = 340;
            empty.Margin = new(12);
            Viewport.Children.Add(empty);
            Viewport.ActualThemeChanged += (_, _) => UpdateColors();
            UpdateColors();
            var sheet = RustyUi.Inset(Viewport);
            sheet.Padding = new(0);
            Surface = new ContentControl
            {
                Content = sheet, IsTabStop = true, UseSystemFocusVisuals = true,
                HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch
            };
            AutomationProperties.SetName(Surface, proof ? "Expanded map preview" : "Branch map");
            var minus = IconButton("\uE8BA", "Zoom out");
            var plus = IconButton("\uE8A3", "Zoom in");
            var fit = IconButton("\uE9A6", "Fit map");
            minus.Click += (_, _) => Zoom(0.8);
            plus.Click += (_, _) => Zoom(1.25);
            fit.Click += (_, _) => Fit();
            ToolTipService.SetToolTip(percent, "Actual size");
            percent.Click += (_, _) => Zoom(1 / Scale);
            Tools = new StackPanel
            {
                Orientation = Orientation.Horizontal, Spacing = 4,
                Children = { minus, percent, plus, fit }
            };
            Viewport.SizeChanged += (_, e) =>
            {
                Viewport.Clip = new RectangleGeometry { Rect = new Rect(0, 0, e.NewSize.Width, e.NewSize.Height) };
                if (centerAfterLayout is Point p) Center(p);
                else if (Fitting) Fit();
            };
            Viewport.PointerWheelChanged += (_, e) =>
            {
                var point = e.GetCurrentPoint(Viewport);
                if (Viewport.PointerCaptures?.Count is not > 0)
                    Zoom(point.Properties.MouseWheelDelta > 0 ? 1.2 : 1 / 1.2, point.Position);
                e.Handled = true;
            };
            if (proof) EnablePreviewPan();
        }

        private void UpdateColors()
        {
            bool dark = Viewport.ActualTheme == ElementTheme.Dark;
            branchLine.Color = dark ? Colors.LightSlateGray : Colors.SlateGray;
            dependencyLine.Color = dark ? Colors.SandyBrown : Colors.Sienna;
        }

        private void EnablePreviewPan()
        {
            uint? pointer = null;
            Point origin = default, pan = default;
            Viewport.PointerPressed += (_, e) =>
            {
                if (pointer != null || !Viewport.CapturePointer(e.Pointer)) return;
                pointer = e.Pointer.PointerId;
                pan = Offset;
                origin = e.GetCurrentPoint(Viewport).Position;
                e.Handled = true;
            };
            Viewport.PointerMoved += (_, e) =>
            {
                if (pointer != e.Pointer.PointerId) return;
                var p = e.GetCurrentPoint(Viewport).Position;
                Pan(pan.X + p.X - origin.X, pan.Y + p.Y - origin.Y);
            };
            Viewport.PointerReleased += (_, e) =>
            {
                if (pointer != e.Pointer.PointerId) return;
                pointer = null;
                Viewport.ReleasePointerCapture(e.Pointer);
            };
            Viewport.PointerCanceled += (_, _) => pointer = null;
            Viewport.PointerCaptureLost += (_, _) => pointer = null;
        }

        private Point WorldPoint(Point p) => new((p.X - Offset.X) / Scale, (p.Y - Offset.Y) / Scale);

        public uint? At(Point screen)
        {
            if (graph == null) return null;
            var p = WorldPoint(screen);
            return graph.Rows.FirstOrDefault(r => r.Position is double[] a && p.X >= a[0] &&
                p.X <= a[0] + graph.CardWidth && p.Y >= a[1] && p.Y <= a[1] + graph.CardHeight)?.Item.Id;
        }

        public void Pan(double x, double y)
        {
            Fitting = false;
            centerAfterLayout = null;
            transform.TranslateX = x;
            transform.TranslateY = y;
        }

        private void Place(Point worldAt, Point screenAt, double factor)
        {
            bool small = Scale < 0.35;
            transform.ScaleX = transform.ScaleY = Math.Clamp(factor, 0.0005, 3);
            Pan(screenAt.X - worldAt.X * Scale, screenAt.Y - worldAt.Y * Scale);
            percent.Content = $"{Scale * 100:0.##}%";
            if (small != (Scale < 0.35)) DetailLevel();
        }

        private Point Middle => new(Viewport.ActualWidth / 2, Viewport.ActualHeight / 2);

        public void Fit()
        {
            centerAfterLayout = null;
            if (graph != null && Viewport.ActualWidth > 0 && Viewport.ActualHeight > 0)
            {
                double zoom = Math.Min(Viewport.ActualWidth / graph.Width, Viewport.ActualHeight / graph.Height);
                Place(new Point(graph.Width / 2, graph.Height / 2), Middle, Math.Min(1, zoom));
            }
            Fitting = true;
        }

        public void Center(Point p)
        {
            if (Viewport.ActualWidth == 0 || Viewport.ActualHeight == 0) centerAfterLayout = p;
            else Place(p, Middle, Math.Max(0.8, Scale));
        }

        private void Zoom(double factor, Point? around = null)
        {
            Point anchor = around ?? Middle;
            Place(WorldPoint(anchor), anchor, Scale * factor);
        }

        public void Draw(Snapshot snapshot)
        {
            graph = snapshot;
            world.Children.Clear();
            Cards.Clear();
            empty.Visibility = ShowIf(snapshot.Rows.Length == 0);
            if (snapshot.Rows.Length == 0)
            {
                Fit();
                return;
            }
            foreach (var edge in snapshot.Edges)
            {
                bool accent = edge.Related || proof;
                var path = new Polyline
                {
                    Points = new(), StrokeThickness = edge.Arrow && accent ? 2.5 : 1.7,
                    StrokeLineJoin = PenLineJoin.Round, IsHitTestVisible = false,
                    Stroke = edge.Arrow ? dependencyLine : branchLine,
                    Opacity = edge.Arrow && !accent ? .7 : 1
                };
                foreach (var pair in edge.Points) path.Points.Add(new Point(pair[0], pair[1]));
                if (edge.Arrow)
                {
                    var tip = edge.Points[^1];
                    if (!snapshot.Dense && Math.Abs(tip[1] - edge.Points[0][1]) < 4000)
                        path.StrokeDashArray = new DoubleCollection { 4, 3 };
                    double x = tip[0] - Math.Sign(tip[0] - edge.Points[^2][0]) * 10;
                    world.Children.Add(new Polygon
                    {
                        Fill = path.Stroke, Opacity = path.Opacity, IsHitTestVisible = false,
                        Points = new PointCollection { new(tip[0], tip[1]), new(x, tip[1] - 5), new(x, tip[1] + 5) }
                    });
                }
                world.Children.Add(path);
            }
            foreach (var branch in snapshot.Rows)
            {
                if (branch.Position is not double[] p) continue;
                var title = (branch.Folded ? $"+{branch.Count - 1}  " : "") + branch.Item.Title;
                var card = new Border
                {
                    Style = StyleFor("Card"),
                    Width = snapshot.CardWidth, Height = snapshot.CardHeight, CornerRadius = new(10), Padding = new(10),
                    BorderBrush = Hue(branch), BorderThickness = !proof && snapshot.Selected == branch.Item.Id ? new(3) : new(5, 1, 1, 1),
                    Child = new StackPanel
                    {
                        Spacing = 4, VerticalAlignment = VerticalAlignment.Center,
                        Children =
                        {
                            new TextBlock { Text = title, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                                TextTrimming = TextTrimming.CharacterEllipsis },
                            Caption(branch.Description)
                        }
                    }
                };
                string summary = $"{title} • {branch.Description}";
                ToolTipService.SetToolTip(card, summary);
                AutomationProperties.SetName(card, summary);
                Canvas.SetLeft(card, p[0]);
                Canvas.SetTop(card, p[1]);
                Cards[branch.Item.Id] = card;
                world.Children.Add(card);
            }
            if (Fitting) Fit();
            DetailLevel();
        }

        private void DetailLevel()
        {
            foreach (var card in Cards.Values)
            {
                card.Child.Visibility = ShowIf(Scale >= 0.35);
                if (Scale < 0.35) card.Background = card.BorderBrush;
                else card.ClearValue(Border.BackgroundProperty);
            }
        }
    }

    private static Grid PreviewMap(Snapshot expanded, string size)
    {
        var proof = new BranchMap(proof: true);
        proof.Draw(expanded);
        var hint = Note($"{size} • Drag to pan and scroll to zoom. " +
            (expanded.Dense ? "Preview shows focused links; the SVG includes all links." : "All branches expanded."));
        return Above(new StackPanel { Spacing = 8, Children = { proof.Tools, hint } }, proof.Surface);
    }
}
