using System;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.Gaming.XboxGameBar;
using Windows.Data.Json;
using Windows.UI;
using Windows.UI.Core;
using Windows.UI.Xaml;
using Windows.UI.Xaml.Controls;
using Windows.UI.Xaml.Media;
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

        static readonly SolidColorBrush Accent = new SolidColorBrush(Color.FromArgb(255, 0x60, 0xA5, 0xFA));
        static readonly SolidColorBrush OnAccent = new SolidColorBrush(Color.FromArgb(255, 0x0B, 0x12, 0x20));
        static readonly SolidColorBrush Card = new SolidColorBrush(Color.FromArgb(255, 0x2C, 0x2D, 0x32));
        static readonly SolidColorBrush Text = new SolidColorBrush(Color.FromArgb(255, 0xF3, 0xF3, 0xF3));
        static readonly SolidColorBrush Green = new SolidColorBrush(Color.FromArgb(255, 0x4A, 0xDE, 0x80));
        static readonly SolidColorBrush Yellow = new SolidColorBrush(Color.FromArgb(255, 0xFB, 0xBF, 0x24));
        static readonly SolidColorBrush Red = new SolidColorBrush(Color.FromArgb(255, 0xF8, 0x71, 0x71));
        static readonly SolidColorBrush Grey = new SolidColorBrush(Color.FromArgb(255, 0xA7, 0xAB, 0xB3));

        public Widget()
        {
            InitializeComponent();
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
                Block("App Haylou N55 fechado", "O widget conversa com o fone pelo haylou-n55.exe, que fica no canto da barra de tarefas.", true);
                Diag.Text = Bridge.LastError;
                StatusDot.Fill = Grey;
                return;
            }
            bool connected = st.ContainsKey("connected") && st.GetNamedBoolean("connected");
            if (!connected)
            {
                string err = st.ContainsKey("error") && st.GetNamedValue("error").ValueType == JsonValueType.String
                    ? st.GetNamedString("error") : "";
                Block("Procurando o fone…", "Tire os fones do estojo. Ele conecta sozinho em alguns segundos.", false);
                Diag.Text = err;
                StatusDot.Fill = Grey;
                return;
            }
            Blocker.Visibility = Visibility.Collapsed;

            int? l = Num(st, "left"), r = Num(st, "right"), c = Num(st, "case"), single = Num(st, "single");
            if (l == null && r == null && single != null) { l = single; r = single; }
            SetBat(BatL, BarL, l);
            SetBat(BatR, BarR, r);
            SetBat(BatC, BarC, c);
            var vals = new[] { l, r }.Where(v => v != null).Select(v => v.Value).ToList();
            int low = vals.Count > 0 ? vals.Min() : -1;
            StatusDot.Fill = low < 0 ? Grey : low <= 15 ? Red : low <= 35 ? Yellow : Green;
            StatusText.Text = Bridge.LastTransport == "tcp" ? "conectado · tcp" : "conectado";

            if (DateTime.Now < holdUntil) return; // não pisca o botão antigo enquanto o fone confirma

            int? anc = Num(st, "anc");
            foreach (var b in new[] { AncOn, AncAdaptive, AncTransp, AncOff })
                Paint(b, anc != null && b.Tag.ToString() == anc.Value.ToString());

            updating = true;
            Game.IsOn = Num(st, "game") == 1;
            updating = false;

            int? eq = Num(st, "eq");
            EqCustom.Visibility = eq == 6 ? Visibility.Visible : Visibility.Collapsed;
            foreach (var b in EqButtons())
                Paint(b, eq != null && b.Tag.ToString() == eq.Value.ToString());
        }

        Button[] EqButtons() => new[] { Eq0, Eq1, Eq2, Eq3, Eq4, Eq5 };

        static void SetBat(TextBlock t, ProgressBar bar, int? v)
        {
            t.Text = v == null ? "–" : v.Value + "%";
            bar.Value = v ?? 0;
            bar.Foreground = v == null ? Grey : v <= 15 ? Red : v <= 35 ? Yellow : Green;
        }

        static void Paint(Button b, bool on)
        {
            b.Background = on ? Accent : Card;
            b.Foreground = on ? OnAccent : Text;
        }

        void Block(string title, string text, bool showOpen)
        {
            BlockTitle.Text = title;
            BlockText.Text = text;
            OpenApp.Visibility = showOpen ? Visibility.Visible : Visibility.Collapsed;
            Blocker.Visibility = Visibility.Visible;
            StatusText.Text = "";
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
            await Send("anc " + b.Tag);
        }

        async void Eq_Click(object sender, RoutedEventArgs e)
        {
            var b = (Button)sender;
            foreach (var x in EqButtons()) Paint(x, x == b);
            EqCustom.Visibility = Visibility.Collapsed;
            int pos = int.Parse(b.Tag.ToString());
            await Send("eq " + EqNames[pos]);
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
