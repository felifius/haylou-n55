using System;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.Gaming.XboxGameBar;
using Windows.Data.Json;
using Windows.UI;
using Windows.UI.Core;
using Windows.UI.ViewManagement;
using Windows.UI.Xaml;
using Windows.UI.Xaml.Controls;
using Windows.UI.Xaml.Media;
using Windows.UI.Xaml.Media.Animation;
using Windows.UI.Xaml.Navigation;

namespace HaylouN55Widget
{
    public sealed partial class Widget : Page
    {
        // posição na tela do app oficial (valor lido) → nome usado no comando "eq"
        static readonly string[] EqNames = { "padrão", "pop", "grave", "rock", "suave", "clássico" };

        XboxGameBarWidget widget;
        readonly DispatcherTimer timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(1500) };
        bool busy, updating;
        DateTime holdUntil = DateTime.MinValue; // depois de um clique, espera o fone confirmar

        static SolidColorBrush Rgb(byte r, byte g, byte b) => new SolidColorBrush(Color.FromArgb(255, r, g, b));
        readonly SolidColorBrush outside = Rgb(0x00, 0x78, 0xD4), card = Rgb(0x2E, 0x2E, 0x2E), cardLine = Rgb(0x4A, 0x4A, 0x4A);
        readonly SolidColorBrush white = Rgb(0xFF, 0xFF, 0xFF), dark = Rgb(0x14, 0x14, 0x14);
        readonly SolidColorBrush low = Rgb(0xFF, 0xD4, 0x3B), veryLow = Rgb(0xFF, 0x9D, 0x94);

        readonly Bud budL = new Bud(false), budR = new Bud(true);
        double door = -1; // parte de cada lado ocupada pelo som de fora (0 a 1); -1 = ainda não desenhou

        public Widget()
        {
            InitializeComponent();
            BudL.Child = budL.View;
            BudR.Child = budR.View;
            timer.Tick += async (s, e) => await Refresh();
        }

        protected override async void OnNavigatedTo(NavigationEventArgs e)
        {
            widget = e.Parameter as XboxGameBarWidget;
            if (widget != null)
            {
                widget.VisibleChanged += async (s, a) =>
                {
                    await Dispatcher.RunAsync(CoreDispatcherPriority.Normal, async () =>
                    {
                        if (widget.Visible) { timer.Start(); await Refresh(); } else timer.Stop();
                    });
                };
            }
            timer.Start();
            await Refresh();
        }

        async Task Refresh()
        {
            if (busy) return;
            busy = true;
            try
            {
                var st = await Bridge.SendAsync("state");
                Render(st);
            }
            finally { busy = false; }
        }

        static int? Num(JsonObject o, string k)
        {
            if (o == null || !o.ContainsKey(k)) return null;
            var v = o.GetNamedValue(k);
            return v.ValueType == JsonValueType.Number ? (int?)(int)v.GetNumber() : null;
        }

        void Render(JsonObject st)
        {
            if (st == null)
            {
                Block("App Haylou N55 fechado", "O widget conversa com o fone pelo app que fica no canto da barra de tarefas.", true);
                Diag.Text = Bridge.LastError;
                return;
            }
            bool connected = st.ContainsKey("connected") && st.GetNamedBoolean("connected");
            if (!connected)
            {
                string err = st.ContainsKey("error") && st.GetNamedValue("error").ValueType == JsonValueType.String
                    ? st.GetNamedString("error") : "";
                Block("Procurando o fone…", "Tire os fones do estojo. Ele conecta sozinho em alguns segundos.", false);
                Diag.Text = err;
                return;
            }
            Blocker.Visibility = Visibility.Collapsed;

            int? l = Num(st, "left"), r = Num(st, "right"), c = Num(st, "case"), single = Num(st, "single");
            bool split = l != null || r != null || c != null;
            TextL.Visibility = TextR.Visibility = split ? Visibility.Visible : Visibility.Collapsed;
            budL.Level((split ? l : single) ?? 0);
            budR.Level((split ? r : single) ?? 0);
            SetBat(BatL, PillL, ChgL, l);
            SetBat(BatR, PillR, ChgR, r);
            LabelC.Text = split ? "Estojo" : "Fones";
            BatC.Text = Percent(split ? c : single);
            bool[] chg = { false, false, false };
            if (st.ContainsKey("charging") && st.GetNamedValue("charging").ValueType == JsonValueType.Array)
            {
                var arr = st.GetNamedArray("charging");
                for (int i = 0; i < 3 && i < arr.Count; i++)
                    chg[i] = arr[i].ValueType == JsonValueType.Boolean && arr[i].GetBoolean();
            }
            ChgL.Visibility = split && chg[0] ? Visibility.Visible : Visibility.Collapsed;
            ChgR.Visibility = chg[1] ? Visibility.Visible : Visibility.Collapsed;
            ChgC.Visibility = chg[2] ? Visibility.Visible : Visibility.Collapsed;
            if (DateTime.Now < holdUntil) return; // não pisca o botão antigo enquanto o fone confirma

            int? anc = Num(st, "anc");
            foreach (var b in new[] { AncOn, AncAdaptive, AncTransp, AncOff })
                Paint(b, anc != null && b.Tag.ToString() == anc.Value.ToString());
            Outside(anc);

            updating = true;
            Game.IsOn = Num(st, "game") == 1;
            updating = false;

            int? eq = Num(st, "eq");
            updating = true;
            if (!EqBox.IsDropDownOpen) EqBox.SelectedIndex = eq != null && eq.Value >= 0 && eq.Value <= 6 ? eq.Value : -1;
            updating = false;
        }

        static string Percent(int? v) => v == null ? "—" : v.Value + "%";

        // em 20% ou menos ganha cor e fundo escuro, para ler também por cima do azul
        void SetBat(TextBlock t, Border pill, FontIcon bolt, int? v)
        {
            bool isLow = v != null && v <= 20;
            t.Text = Percent(v);
            t.Foreground = bolt.Foreground = !isLow ? white : v <= 10 ? veryLow : low;
            pill.Background = isLow ? dark : null;
            pill.Padding = new Thickness(isLow ? 6 : 0, 0, isLow ? 6 : 0, 0);
        }

        void Paint(Button b, bool on)
        {
            b.Background = on ? outside : card;
            b.BorderBrush = on ? white : cardLine;
            b.Foreground = white;
        }

        /// O azul abre ou fecha conforme o modo de ruído (mesmas medidas de src/stage.rs).
        void Outside(int? anc)
        {
            double to = anc == 1 || anc == 4 ? 0.10 : anc == 0 ? 0.19 : anc == 2 ? 1 : 0;
            Varies.Visibility = anc == 4 ? Visibility.Visible : Visibility.Collapsed;
            var back = anc == 2 ? outside : dark;
            budL.Back(back);
            budR.Back(back);
            if (to == door) return;
            bool still = door < 0 || !new UISettings().AnimationsEnabled;
            door = to;
            var sb = new Storyboard();
            foreach (var t in new[] { DoorL, DoorR })
            {
                var a = new DoubleAnimation
                {
                    To = to,
                    Duration = TimeSpan.FromMilliseconds(still ? 0 : 280),
                    EasingFunction = new QuarticEase { EasingMode = EasingMode.EaseInOut }
                };
                Storyboard.SetTarget(a, t);
                Storyboard.SetTargetProperty(a, "ScaleX");
                sb.Children.Add(a);
            }
            sb.Begin();
        }

        void Root_SizeChanged(object sender, SizeChangedEventArgs e) => Fit();

        /// Os fones ocupam o espaço que sobra dos controles; no mínimo 92 de altura (aí o resto rola).
        void Fit()
        {
            double w = Root.ActualWidth, h = Root.ActualHeight;
            if (w <= 0 || h <= 0) return;
            Options.Measure(new Windows.Foundation.Size(w, double.PositiveInfinity));
            Stage.Height = Math.Max(92, h - Options.DesiredSize.Height);
            double bud = Stage.Height >= 230 && w >= 420 ? 139 : w < 320 ? 64 : 75;
            foreach (var b in new[] { BudL, BudR })
            {
                b.Height = bud;
                b.Width = bud * 78 / 128;
            }
            BatL.FontSize = BatR.FontSize = bud > 100 ? 30 : bud < 70 ? 18 : 22;
            SideL.Margin = new Thickness(w * 0.11, 0, 0, 14);
            SideR.Margin = new Thickness(0, 0, w * 0.11, 14);
        }

        void Block(string title, string text, bool showOpen)
        {
            BlockTitle.Text = title;
            BlockText.Text = text;
            OpenApp.Visibility = showOpen ? Visibility.Visible : Visibility.Collapsed;
            Blocker.Visibility = Visibility.Visible;
        }

        async Task Send(string cmd)
        {
            holdUntil = DateTime.Now.AddSeconds(2.5);
            await Bridge.SendAsync(cmd);
            await Task.Delay(700);
            holdUntil = DateTime.MinValue;
            await Refresh();
        }

        async void Anc_Click(object sender, RoutedEventArgs e)
        {
            var b = (Button)sender;
            foreach (var x in new[] { AncOn, AncAdaptive, AncTransp, AncOff }) Paint(x, x == b);
            Outside(int.Parse(b.Tag.ToString()));
            await Send("anc " + b.Tag);
        }

        async void Eq_Changed(object sender, SelectionChangedEventArgs e)
        {
            if (updating || EqBox.SelectedIndex < 0 || EqBox.SelectedIndex >= EqNames.Length) return;
            await Send("eq " + EqNames[EqBox.SelectedIndex]);
        }

        async void Game_Toggled(object sender, RoutedEventArgs e)
        {
            if (updating) return;
            await Send("game " + (Game.IsOn ? "1" : "0"));
        }

        async void OpenApp_Click(object sender, RoutedEventArgs e)
        {
            await Windows.System.Launcher.LaunchUriAsync(new Uri("haylou-n55:abrir"));
            await Task.Delay(2500);
            await Refresh();
        }
    }
}
