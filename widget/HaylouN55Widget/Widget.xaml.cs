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

        static readonly SolidColorBrush Accent = new SolidColorBrush(Color.FromArgb(255, 0x4C, 0xC2, 0xFF));
        static readonly SolidColorBrush OnAccent = new SolidColorBrush(Color.FromArgb(255, 0x00, 0x00, 0x00));
        static readonly SolidColorBrush Card = new SolidColorBrush(Color.FromArgb(255, 0x2D, 0x2D, 0x2D));
        static readonly SolidColorBrush Text = new SolidColorBrush(Color.FromArgb(255, 0xF3, 0xF3, 0xF3));
        static readonly SolidColorBrush Yellow = new SolidColorBrush(Color.FromArgb(255, 0xFC, 0xE1, 0x00));
        static readonly SolidColorBrush Red = new SolidColorBrush(Color.FromArgb(255, 0xFF, 0x99, 0xA4));
        static readonly SolidColorBrush Grey = new SolidColorBrush(Color.FromArgb(255, 0x9E, 0x9E, 0x9E));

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
            LabelL.Text = split ? "Esquerdo" : "Fones";
            ColR.Visibility = ColC.Visibility = split ? Visibility.Visible : Visibility.Collapsed;
            SetBat(BatL, BarL, split ? l : single);
            SetBat(BatR, BarR, r);
            SetBat(BatC, BarC, c);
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
            string ancName = AncName(Num(st, "anc"));
            string eqName = st.ContainsKey("eq_name") && st.GetNamedValue("eq_name").ValueType == JsonValueType.String
                ? st.GetNamedString("eq_name") : "—";
            StatusText.Text = "Conectado  ·  Ruído: " + ancName + "  ·  EQ: " + eqName;

            if (DateTime.Now < holdUntil) return; // não pisca o botão antigo enquanto o fone confirma

            int? anc = Num(st, "anc");
            foreach (var b in new[] { AncOn, AncAdaptive, AncTransp, AncOff })
                Paint(b, anc != null && b.Tag.ToString() == anc.Value.ToString());

            updating = true;
            Game.IsOn = Num(st, "game") == 1;
            updating = false;

            int? eq = Num(st, "eq");
            updating = true;
            if (!EqBox.IsDropDownOpen) EqBox.SelectedIndex = eq != null && eq.Value >= 0 && eq.Value <= 6 ? eq.Value : -1;
            updating = false;
        }

        static string AncName(int? v)
        {
            switch (v)
            {
                case 0: return "Desligado";
                case 1: return "ANC";
                case 2: return "Transparência";
                case 4: return "Adaptativo";
                default: return "—";
            }
        }

        static void SetBat(TextBlock t, ProgressBar bar, int? v)
        {
            t.Text = v == null ? "–" : v.Value + "%";
            bar.Value = v ?? 0;
            bar.Foreground = v == null ? Grey : v <= 15 ? Red : v <= 35 ? Yellow : Accent;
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
