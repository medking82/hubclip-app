using System;
using System.Diagnostics;
using System.Threading.Tasks;
using System.Windows.Threading;

namespace HubClip
{
    /// The window owns the model on the dispatcher. Only asking the core runs in the background.
    sealed class SetupModel
    {
        readonly Dispatcher main = Dispatcher.CurrentDispatcher;
        readonly Func<object, Task<SetupView>> ask;
        readonly DispatcherTimer timer;
        Task<SetupView> inFlight;
        object queued;
        bool acting, joining, closing;

        public SetupView View { get; private set; }
        public bool Failed { get; private set; }
        public bool IsOpen { get; private set; }
        public bool Locked => joining || View.Joining || closing;
        public event Action Changed;

        public SetupModel(Func<object, Task<SetupView>> ask, SetupView view = null)
        {
            this.ask = ask;
            View = view ?? new SetupView();
            timer = new DispatcherTimer(DispatcherPriority.Background, main);
            timer.Tick += (s, e) =>
            {
                timer.Stop();
                Send(Asks.Look);
            };
        }

        public void Open(Item? item = null) => Send(Asks.Open(item));
        public void Close() => Send(Asks.Close);

        /// On exit the dispatcher may stop before it can deliver the answer.
        public void Finish()
        {
            Close();
            if (closing) inFlight?.Wait(TimeSpan.FromSeconds(2));
        }

        public void Send(object action)
        {
            main.VerifyAccess();
            var locked = Locked;
            var look = Equals(action, Asks.Look);
            if (Asks.IsOpen(action) && !IsOpen)
            {
                if (closing) return;
                IsOpen = true;
            }
            else if (Equals(action, Asks.Close))
            {
                if (!IsOpen) return;
                IsOpen = false;
                closing = true;
            }
            else if (look)
            {
                if (!IsOpen || inFlight != null) return;
            }
            else if (!IsOpen || acting || locked) return;

            timer.Stop();
            acting = !look;
            if (Asks.IsJoin(action)) joining = true;
            if (closing)
            {
                // Close takes the queued action's place and follows the worker,
                // so it can answer even while Finish is blocking the dispatcher.
                queued = null;
                Request(action, inFlight);
            }
            else if (inFlight != null) queued = action;
            else Request(action);
            if (Locked != locked) Changed?.Invoke();
        }

        void Request(object action, Task<SetupView> after = null)
        {
            var polled = Equals(action, Asks.Look) ? Stopwatch.StartNew() : null;
            var request = Task.Run(async () =>
            {
                if (after != null) await after.ConfigureAwait(false);
                try { return await ask(action).ConfigureAwait(false); }
                catch (Exception) { return null; }
            });
            inFlight = request;
            _ = Answer(request, polled);
        }

        async Task Answer(Task<SetupView> request, Stopwatch polled)
        {
            var answer = await request.ConfigureAwait(false);
            _ = main.BeginInvoke(new Action(() =>
            {
                // Close may have taken over while this answer was on its way.
                if (inFlight != request) return;
                inFlight = null;
                if (queued != null)
                {
                    var next = queued;
                    queued = null;
                    Request(next);
                    return;
                }

                var locked = Locked;
                var failed = Failed;
                acting = joining = false;
                Failed = answer == null;
                if (closing)
                {
                    answer = answer ?? new SetupView();
                    closing = false;
                }
                var changed = answer != null && !View.Same(answer);
                if (changed) View = answer;
                Poll(polled?.Elapsed ?? TimeSpan.Zero);
                if (changed || Failed != failed || Locked != locked) Changed?.Invoke();
            }));
        }

        void Poll(TimeSpan elapsed)
        {
            if (!IsOpen) return;
            var quick = View.Joining || View.MonitorBusy || (View.Step switch
            {
                Step.TvSearch or Step.TvAllow or Step.HdmiTry or Step.Learn or Step.Code => true,
                Step.Welcome or Step.TvFound or Step.TvNone or Step.Hdmi or Step.HdmiPick
                    or Step.MonitorAllow or Step.MonitorInput or Step.MonitorPick or Step.MonitorSilent or Step.Learned
                    or Step.LearnNone or Step.LearnTrace or Step.Join or Step.Check => false,
            });
            var remaining = TimeSpan.FromMilliseconds(quick ? 200 : 1000) - elapsed;
            timer.Interval = remaining > TimeSpan.Zero ? remaining : TimeSpan.Zero;
            timer.Start();
        }
    }
}
