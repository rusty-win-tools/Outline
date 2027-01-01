using System.Text.Json;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private sealed record Item(uint Id, uint? Parent, string Title, string Notes, string Stage, string Owner, string Blocker, uint[] Needs);
    private sealed record Branch(Item Item, int Depth, int Count, bool Folded, bool Blocked, string Description,
        string[] Reasons, uint[] Dependents, double[]? Position);
    private sealed record Edge(bool Arrow, bool Related, double[][] Points);
    private sealed record Snapshot(string Name, string Filename, uint? Selected, Branch[] Rows, Edge[] Edges,
        bool Focused, bool Dense, bool Undo, bool Redo, int Tasks, int Done, int Blocked,
        double Width, double Height, double CardWidth, double CardHeight, string? Path, string? Backup);

    private readonly JsonSerializerOptions outlineOptions = new() { PropertyNameCaseInsensitive = true };
    private static readonly string[] Stages = ["idea", "todo", "doing", "done"];
    private static readonly string[] StageNames = ["Idea", "To do", "Doing", "Done"];
    private static readonly string[] Formats = ["outline", "tasks", "map", "copy"];
    private readonly ListView ideas = new(), tasks = new();
    private readonly TextBox search = Field("Search ideas, notes, owners or #ID"), findTasks = Field("Find a task");
    private readonly ComboBox filter = new() { ItemsSource = new[] { "All tasks", "Ready", "Doing", "Blocked", "Done" }, SelectedIndex = 0 };
    private readonly TextBlock progress = Caption(""), taskCounts = Caption(""), guidance = Note("");
    private readonly ProgressBar completed = new() { Maximum = 1, Height = 5 };
    private readonly TextBlock outlineHint = Note("");
    private readonly Border taskHeader = RustyUi.Inset(Row(new Border { Width = 4 },
        TaskColumns(Caption("Task"), Caption("Owner"), Caption("Status")), new Border { Width = 32 }));
    private bool wideTasks;
    private readonly Button retry = new() { Content = "Try again", Visibility = Visibility.Collapsed };
    private readonly TextBlock folderPath = new() { TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
    private readonly StackPanel[] details = [new(), new(), new()];
    private readonly List<Button> undo = [], redo = [];
    private readonly TextBox name = Field("Project name"), filename = Field("File name without extension");
    private readonly ComboBox format = new()
    {
        Header = "Save as", HorizontalAlignment = HorizontalAlignment.Stretch,
        ItemsSource = new[] { "Markdown outline • .md", "Task checklist • .md", "Expanded map • .svg", "Editable copy • .outline" },
        SelectedIndex = 0
    };
    private readonly ContentControl preview = new()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch
    };
    private readonly BranchMap map = new();
    private readonly ToggleButton link = new() { Content = "Link" };
    private readonly ComboBox mapPick = new() { MaxWidth = 178, PlaceholderText = "Find an item" };
    private readonly TextBlock mapHint = Note("");
    private Snapshot? book;
    private uint? selection;
    private int page;
    private bool busy, updating, exporting;
    private int previewGeneration;
    private Func<bool>? pending;
    private TextBox? adding;
    private bool Unapplied => page == 3 ? book != null && name.Text != book.Name :
        adding?.Text.Length > 0 || pending?.Invoke() == true;
    private uint? dragPointer, dragItem;
    private Point origin, offsets;
    private Branch? SelectedBranch => book?.Rows.FirstOrDefault(r => r.Item.Id == selection);
    private Branch Lookup(uint id) => book!.Rows.First(r => r.Item.Id == id);

    private static TextBox Field(string placeholder)
    {
        var field = new TextBox { PlaceholderText = placeholder };
        AutomationProperties.SetName(field, placeholder);
        return field;
    }

    private static TextBlock Note(string text)
    {
        var note = Caption(text);
        note.TextWrapping = TextWrapping.Wrap;
        return note;
    }

    private static Grid TaskColumns(FrameworkElement task, FrameworkElement owner, FrameworkElement stage) =>
        RustyUi.Cells((task, 2.5), (owner, 1.25), (stage, 1));

    private static Grid WithAction(FrameworkElement field, FrameworkElement action)
    {
        var row = RustyUi.Cells((field, 1), (action, 1));
        row.ColumnDefinitions[1].Width = GridLength.Auto;
        action.VerticalAlignment = VerticalAlignment.Bottom;
        return row;
    }

    private static Grid Above(FrameworkElement header, FrameworkElement body)
    {
        var grid = new Grid { RowSpacing = 10 };
        grid.RowDefinitions.Add(new() { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new());
        Grid.SetRow(body, 1);
        grid.Children.Add(header);
        grid.Children.Add(body);
        return grid;
    }

    private static Grid Split(FrameworkElement left, FrameworkElement right, double minWidth = 280)
    {
        var grid = new Grid { ColumnSpacing = 12 };
        grid.RowDefinitions.Add(new());
        grid.RowDefinitions.Add(new() { Height = new GridLength(0) });
        grid.ColumnDefinitions.Add(new());
        grid.ColumnDefinitions.Add(new() { Width = new GridLength(minWidth) });
        Grid.SetColumn(right, 1);
        grid.Children.Add(left);
        grid.Children.Add(right);
        void Fit(double width)
        {
            bool visible = right.Visibility == Visibility.Visible;
            bool stacked = visible && width < minWidth + 350;
            grid.ColumnDefinitions[1].Width = new GridLength(visible && !stacked ? Math.Clamp(width * .34, minWidth, 370) : 0);
            grid.RowDefinitions[1].Height = stacked ? new GridLength(.72, GridUnitType.Star) : new GridLength(0);
            grid.ColumnSpacing = visible && !stacked ? 12 : 0;
            grid.RowSpacing = stacked ? 12 : 0;
            Grid.SetColumn(right, stacked ? 0 : 1);
            Grid.SetRow(right, stacked ? 1 : 0);
        }
        grid.SizeChanged += (_, e) => Fit(e.NewSize.Width);
        right.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => Fit(grid.ActualWidth));
        return grid;
    }

    private void BuildPages()
    {
        CanClosePreviewAsync = async () => !busy && !opening && !exporting && dragPointer == null && await LeaveFields();
        ReceivePathsAsync = ReviewOutline;
        WireOutline();
        WireAutosave();
        AutomationProperties.SetName(ideas, "Project hierarchy");
        AutomationProperties.SetName(tasks, "Task queue");
        AutomationProperties.SetName(filter, "Task filter");
        AutomationProperties.SetName(mapPick, "Locate on map");
        AutomationProperties.SetName(completed, "Completed tasks");
        foreach (var list in new[] { ideas, tasks })
        {
            list.SelectionChanged += async (_, _) =>
            {
                if (updating || list.SelectedItem is not ListViewItem { Tag: uint id }) return;
                await GuardAsync(() => Pick(id));
                if (selection != id && list.SelectedItem is ListViewItem { Tag: uint current } && current == id)
                    SelectRow(list);
            };
        }
        search.TextChanged += (_, _) =>
        {
            outlineHint.Text = search.Text.Trim().Length == 0 ?
                "Drag onto a branch to move. Double-click to rename." : "Includes folded items. Clear search to reorder.";
            RenderList(false);
        };
        findTasks.TextChanged += (_, _) => RenderList(true);
        filter.SelectionChanged += (_, _) => RenderList(true);
        taskHeader.Padding = new(8, 5, 8, 5);
        taskHeader.Visibility = Visibility.Collapsed;
        tasks.SizeChanged += (_, e) =>
        {
            bool wide = e.NewSize.Width >= 490;
            if (wideTasks == wide) return;
            wideTasks = wide;
            RenderList(true);
        };
        retry.Click += async (_, _) => await GuardAsync(() => Edit(new { op = "state" }));
        outlineHint.Text = "Drag onto a branch to move. Double-click to rename.";
        var expand = ActionButton("Expand all", () => Edit(new { op = "expand_all" }));
        var rename = IconButton("\uE70F", "Rename project");
        rename.Click += async (_, _) => await GuardAsync(() => NameProject(false));
        var header = new StackPanel
        {
            Spacing = 8, Children = { Row(rename, progress, retry), WithAction(search, expand), outlineHint }
        };
        filter.HorizontalAlignment = HorizontalAlignment.Stretch;
        AddWorkspace(0, "Outline", "\uE8FD", Above(header, ideas));
        AddWorkspace(1, "Map", "\uE8CE", BuildMap());
        AddWorkspace(2, "Tasks", "\uE9D5", Above(new StackPanel
        {
            Spacing = 8, Children = { taskCounts, completed, RustyUi.Pair(filter, findTasks, 310, .58), taskHeader }
        }, tasks));
        AddPage("Projects & export", "\uE8B7", Projects(), () => Show(3), ProjectMenu());
    }

    private void AddWorkspace(int index, string title, string glyph, FrameworkElement surface)
    {
        var back = IconButton("\uE7A7", "Undo last edit");
        var next = IconButton("\uE7A6", "Redo last edit");
        undo.Add(back);
        redo.Add(next);
        back.Click += async (_, _) => await GuardAsync(() => Edit(new { op = "undo" }));
        next.Click += async (_, _) => await GuardAsync(() => Edit(new { op = "redo" }));
        details[index].Spacing = 9;
        details[index].Padding = new(0, 0, 6, 0);
        var card = Card(new ScrollViewer { Content = details[index] });
        card.Padding = new(14);
        var layout = Split(surface, card);
        var toggle = new ToggleButton { Content = "Details", IsChecked = true };
        toggle.Click += (_, _) =>
        {
            if (Unapplied) { toggle.IsChecked = true; Notify("Apply or reset your changes first."); return; }
            SetInspector(index, toggle.IsChecked == true);
        };
        inspectors.Add((card, toggle));
        AddPage(title, glyph, layout, () => Show(index), RustyUi.Toolbar(AddMenu(index), back, next, toggle, ProjectMenu()));
    }

    private async Task<bool> LeaveFields()
    {
        if (pending?.Invoke() == true) await SaveDetails();
        if (pending?.Invoke() == true) return false;
        return !Unapplied || await ConfirmAsync("Discard unfinished entry?",
            "The new item or project name has not been applied. Saved items will be kept.", "Discard");
    }

    private async Task Show(int index)
    {
        if (index == page && (busy || Unapplied || opening || exporting)) return;
        try
        {
            if (busy || exporting || opening || !await LeaveFields())
            {
                GoTo(page);
                return;
            }
        }
        catch (Exception error) when (error is PreviewException or InvalidOperationException)
        {
            GoTo(page);
            throw;
        }
        if (index != hostIndex) return;
        EndDetails();
        adding = null;
        page = index;
        search.Text = findTasks.Text = "";
        if (page == 1) map.Fit();
        link.IsChecked = false;
        if (book == null)
        {
            if (!busy) await Edit(new { op = "state" });
        }
        else Render();
        if (page == 3 && book != null) await Preview();
    }

    private async Task Edit(object request, bool fromFields = false, bool selectionOnly = false, bool keepInspector = false)
    {
        if (busy || exporting || opening) throw new InvalidOperationException("Wait for the current project operation.");
        if (!fromFields && pending?.Invoke() == true) await SaveDetails();
        if (!fromFields && Unapplied)
        {
            if (page == 1) DrawMap();
            else RenderList(page == 2);
            throw new InvalidOperationException("Apply your details, add the new item, or reset the fields first.");
        }
        busy = true;
        if (page < 3 && !keepInspector && inspectors[page].Card.Child is ScrollViewer viewer) viewer.IsEnabled = false;
        name.IsEnabled = false;
        progress.Text = taskCounts.Text = book == null ? "Loading project…" : keepInspector ? "Saving locally…" : "Updating project…";
        try
        {
            book = (await CallAsync(request)).Deserialize<Snapshot>(outlineOptions)
                ?? throw new InvalidOperationException("Project unavailable.");
            selection = book.Selected;
            if (!selectionOnly && !keepInspector) link.IsChecked = false;
            if (selectionOnly && page is 0 or 2)
            {
                SelectRow(page == 0 ? ideas : tasks);
                Inspect();
            }
            else Render(keepInspector);
        }
        finally
        {
            busy = false;
            foreach (var inspector in inspectors)
                if (inspector.Card.Child is ScrollViewer scroll) scroll.IsEnabled = true;
            name.IsEnabled = true;
            ShowProgress();
        }
    }

    private void SelectRow(ListView list)
    {
        updating = true;
        try
        {
            list.SelectedItem = list.Items.OfType<ListViewItem>().FirstOrDefault(entry => entry.Tag is uint id && id == selection);
            if (list.SelectedItem != null) list.ScrollIntoView(list.SelectedItem);
        }
        finally { updating = false; }
    }

    private void ShowProgress()
    {
        retry.Visibility = ShowIf(book == null);
        string status = pending?.Invoke() == true ? "Unsaved details" : "Saved locally";
        progress.Text = book == null ? "Project unavailable • Data not replaced." : $"{book.Name}   ·   {book.Rows.Length} items   ·   {status}";
        ToolTipService.SetToolTip(progress, book?.Path ?? "Fix or move the unreadable local project and retry.");
        taskCounts.Text = book == null ? progress.Text : $"{book.Done} of {book.Tasks} done   ·   {book.Blocked} blocked";
        completed.Value = book == null || book.Tasks == 0 ? 0 : (double)book.Done / book.Tasks;
    }

    private void Render(bool keepInspector = false)
    {
        if (book == null) return;
        foreach (var b in undo) b.IsEnabled = book.Undo;
        foreach (var b in redo) b.IsEnabled = book.Redo;
        if (page == 3)
        {
            name.Text = book.Name;
            guidance.Text = $"{book.Rows.Length} items • {book.Tasks} tasks • {book.Done} complete";
            folderPath.Text = book.Path ?? "";
            ResetPreview();
            return;
        }
        if (page == 1) DrawMap();
        else RenderList(page == 2);
        if (keepInspector) UpdateDetails?.Invoke();
        else Inspect();
    }

    private async Task Pick(uint id)
    {
        if (busy || opening || exporting || book == null) return;
        if (link.IsChecked == true && selection is uint from)
        {
            link.IsChecked = false;
            MapHint();
            await Edit(new { op = "link", id = from, target = id });
            return;
        }
        if (id != selection) await Edit(new { op = "select", id }, selectionOnly: true);
    }

    private void RenderList(bool queue)
    {
        if (book == null || page != (queue ? 2 : 0)) return;
        var list = queue ? tasks : ideas;
        string query = (queue ? findTasks : search).Text.Trim();
        bool Match(string text) => text.Contains(query, StringComparison.OrdinalIgnoreCase);
        updating = true;
        list.Items.Clear();
        list.Header = null;
        foreach (var r in book.Rows)
        {
            var n = r.Item;
            if (!queue && query.Length == 0 && r.Position == null) continue;
            if (queue && (n.Stage == "idea" || !(filter.SelectedIndex switch
            {
                1 => n.Stage == "todo" && !r.Blocked, 2 => n.Stage == "doing", 3 => r.Blocked, 4 => n.Stage == "done", _ => true
            }))) continue;
            if (!Match(n.Title) && !Match(n.Owner) && !Match(n.Notes) && !Match(n.Blocker) &&
                !Match($"#{n.Id}") && !r.Reasons.Any(Match)) continue;
            var title = !queue && r.Folded && query.Length == 0 ? $"+{r.Count - 1}   {n.Title}" : n.Title;
            var label = new StackPanel { Spacing = 3 };
            if (queue && wideTasks)
            {
                var owner = string.IsNullOrWhiteSpace(n.Owner) ? "Unassigned" : n.Owner;
                label.Children.Add(TaskColumns(Label(title), RustyUi.Cell(owner, muted: true),
                    RustyUi.Cell(StageNames[Array.IndexOf(Stages, n.Stage)])));
                label.Children.Add(Caption($"#{n.Id}"));
            }
            else
            {
                label.Children.Add(Label(title));
                label.Children.Add(RustyUi.Cell(r.Description, muted: true));
            }
            var stripe = new Border { Background = Hue(r), Width = 4, CornerRadius = new(2), Height = 32 };
            FrameworkElement action;
            string summary = $"{n.Title} • {r.Description}";
            if (queue)
            {
                var done = new CheckBox
                {
                    IsChecked = n.Stage == "done", IsEnabled = !r.Blocked, MinWidth = 0, Width = 32
                };
                AutomationProperties.SetName(done, $"Complete or reopen {n.Title}");
                ToolTipService.SetToolTip(done, r.Blocked ? "Resolve blockers first." : "Complete or reopen this task.");
                done.Click += async (_, _) =>
                {
                    done.IsChecked = n.Stage == "done";
                    await GuardAsync(() => Edit(new { op = "toggle", id = n.Id }));
                };
                action = done;
                if (r.Blocked)
                {
                    var reason = "Waiting for: " + string.Join(" • ", r.Reasons);
                    label.Children.Add(RustyUi.Cell(reason, muted: true));
                    summary += "\n" + reason;
                }
            }
            else
            {
                var fold = IconButton(r.Folded ? "\uE76C" : "\uE70D", r.Folded ? "Expand branch" : "Fold branch");
                fold.Visibility = ShowIf(r.Count > 1 && query.Length == 0);
                fold.Click += async (_, _) => await GuardAsync(() => Edit(new { op = "fold", id = n.Id }));
                action = fold;
            }
            var row = Row(stripe, label, action);
            row.Margin = new(queue ? 0 : Math.Min(112, r.Depth * 16), 7, 0, 7);
            var entry = new ListViewItem { Tag = n.Id, Content = row, Style = StyleFor("ResultItem"), Padding = new(8, 0, 8, 0) };
            AutomationProperties.SetName(entry, summary);
            ToolTipService.SetToolTip(entry, summary);
            EnableRow(entry, n.Id, queue);
            list.Items.Add(entry);
            if (selection == n.Id) list.SelectedItem = entry;
        }
        if (queue) taskHeader.Visibility = ShowIf(wideTasks && list.Items.Count > 0);
        if (list.Items.Count == 0)
            list.Header = book.Rows.Length == 0
                ? RustyUi.Empty("\uE8FD", "Start your outline", "Choose Add for a top-level idea or task. Press Insert to add a child.")
                : queue && book.Tasks == 0
                    ? RustyUi.Empty("\uE9D5", "No tasks yet", "Add a task here or select Make task on an idea in Outline.")
                    : RustyUi.Empty("\uE721", "No matches", queue ? "Clear the search or change the task filter." : "Try a title, owner or #ID.");
        if (list.SelectedItem is not null && query.Length == 0) list.ScrollIntoView(list.SelectedItem);
        updating = false;
    }

    private void Inspect()
    {
        if (book == null || page > 2) return;
        EndDetails();
        var panel = details[page];
        panel.Children.Clear();
        if (inspectors[page].Card.Child is ScrollViewer { IsLoaded: true } scroll) scroll.ChangeView(null, 0, null, true);
        var r = SelectedBranch;
        var add = Field(page == 2 ? "New task" : "New idea");
        adding = add;
        add.MaxLength = 240;
        var task = makeTask = new CheckBox { Content = "Add as task", IsChecked = page == 2, MinWidth = 0 };
        var place = new ComboBox
        {
            ItemsSource = r == null ? new[] { "Top level" } : new[] { "Top level", "Child", "Sibling" },
            SelectedIndex = r != null && page != 2 ? 1 : 0,
            HorizontalAlignment = HorizontalAlignment.Stretch
        };
        AutomationProperties.SetName(place, "Insert position");
        addPlace = place;
        var create = ActionButton("Add", createItem = async () =>
        {
            if (pending?.Invoke() == true) await SaveDetails();
            if (pending?.Invoke() == true) throw new InvalidOperationException("Finish editing the current item first.");
            string position = new[] { "root", "child", "peer" }[place.SelectedIndex];
            await Edit(new { op = "add", place = position, id = selection, title = add.Text.Trim(), stage = task.IsChecked == true ? "todo" : "idea" }, true);
            search.Text = findTasks.Text = "";
            filter.SelectedIndex = 0;
            if (page == 1 && !map.Fitting) CenterSelection();
            FocusWorkspace();
        }, true);
        var reset = IconButton("\uE777", "Reset unapplied fields");
        reset.Click += (_, _) => { if (!busy) { Inspect(); ShowProgress(); } };
        var insert = new StackPanel { Spacing = 8, Children = { WithAction(add, create) } };
        insert.Children.Add(page == 2 ? WithAction(place, reset) : RustyUi.Toolbar(place, task, reset));
        panel.Children.Add(RustyUi.Inset(insert));
        if (r == null)
        {
            panel.Children.Add(Note("Select an idea to edit it, move its branch or add prerequisites."));
            panel.Children.Add(ActionButton("Quick guide", QuickGuide));
            return;
        }
        var n = r.Item;
        uint id = n.Id;
        var description = Note(r.Description);
        panel.Children.Add(description);
        var title = editTitle = new TextBox { Header = "Title", Text = n.Title, MaxLength = 240, TextWrapping = TextWrapping.Wrap, MaxHeight = 96 };
        var stage = new ComboBox
        {
            Header = "Status", ItemsSource = StageNames, HorizontalAlignment = HorizontalAlignment.Stretch,
            SelectedIndex = Array.IndexOf(Stages, n.Stage)
        };
        var owner = new TextBox { Header = "Owner", Text = n.Owner, MaxLength = 160, PlaceholderText = "Unassigned" };
        var blocker = new TextBox { Header = "External blocker", Text = n.Blocker, MaxLength = 400, PlaceholderText = "Clear when resolved" };
        var notes = new TextBox { Header = "Notes", AcceptsReturn = true, Text = n.Notes, MaxLength = 8192, TextWrapping = TextWrapping.Wrap, MinHeight = 80, MaxHeight = 180 };
        panel.Children.Add(title);
        var toggle = ActionButton("", () => Edit(new { op = "toggle", id }));
        panel.Children.Add(WithAction(stage, toggle));
        var waiting = new TextBlock { TextWrapping = TextWrapping.Wrap };
        panel.Children.Add(waiting);
        panel.Children.Add(owner);
        panel.Children.Add(blocker);
        panel.Children.Add(notes);
        var status = Note("");
        panel.Children.Add(status);
        panel.Children.Add(RustyUi.Toolbar(ActionButton("Save now", SaveDetails, true), ActionButton("Save copy…", SaveCopy)));
        void RefreshItem()
        {
            var current = Lookup(id);
            description.Text = current.Description;
            toggle.Content = current.Item.Stage switch { "idea" => "Make task", "done" => "Reopen", _ => "Complete" };
            toggle.IsEnabled = stage.SelectedIndex == Array.IndexOf(Stages, current.Item.Stage) &&
                (!current.Blocked || current.Item.Stage == "idea");
            waiting.Text = "Waiting for: " + string.Join(" • ", current.Reasons);
            waiting.Visibility = ShowIf(current.Blocked);
        }
        RefreshItem();
        stage.SelectionChanged += (_, _) => { if (editTitle == title) RefreshItem(); };
        UpdateDetails = RefreshItem;
        BindDetails(id, title, stage, owner, blocker, notes, status);
        panel.Children.Add(Label("Prerequisites"));
        if (n.Needs.Length == 0) panel.Children.Add(Caption("No prerequisites"));
        foreach (uint target in n.Needs)
        {
            var prerequisite = Lookup(target);
            panel.Children.Add(WithAction(VisitButton(prerequisite),
                ActionButton("Unlink", () => Edit(new { op = "unlink", id, target }))));
        }
        if (r.Dependents.Length != 0)
        {
            panel.Children.Add(Label($"Needed by   ·   {r.Dependents.Length}"));
            foreach (var target in r.Dependents) panel.Children.Add(VisitButton(Lookup(target)));
        }
        if (book.Rows.Length > 1)
            panel.Children.Add(RustyUi.Toolbar(ActionButton("Link…", () => PickTarget(Lookup(id), true)),
                ActionButton("Move…", () => PickTarget(Lookup(id), false))));
        var visit = RustyUi.Toolbar();
        if (page != 0) visit.Children.Add(ActionButton("Outline", () => Visit(id)));
        if (page != 1) visit.Children.Add(ActionButton("Show on map", () => Visit(id, 1)));
        panel.Children.Add(visit);
        panel.Children.Add(Label("Branch"));
        Button Move(string direction) => ActionButton(direction, () => Edit(new { op = "move", id, direction = direction.ToLowerInvariant() }));
        var rearrange = RustyUi.Toolbar(Move("Up"), Move("Down"),
            ActionButton("To root", () => Edit(new { op = "move", id, direction = "under" })),
            Move("Indent"), Move("Outdent"));
        branchMoves = rearrange;
        rearrange.Visibility = ShowIf(page != 0 || search.Text.Trim().Length == 0);
        panel.Children.Add(rearrange);
        if (r.Count > 1) panel.Children.Add(ActionButton(r.Folded ? "Expand branch" : "Fold branch", () => Edit(new { op = "fold", id })));
        panel.Children.Add(ActionButton("Delete branch", () => DeleteBranch(Lookup(id))));
    }

    private static SolidColorBrush Hue(Branch r) => new(r.Blocked ? Colors.OrangeRed : r.Item.Stage switch
    {
        "doing" => Colors.DodgerBlue, "todo" => Colors.SteelBlue, "done" => Colors.SeaGreen, _ => Colors.MediumPurple
    });

    private Grid BuildMap()
    {
        var center = IconButton("\uE81D", "Center selection (F6)");
        center.Click += (_, _) => CenterSelection();
        allLinks.Click += async (_, _) =>
        {
            await GuardAsync(() => Edit(new { op = "focus_links", focused = allLinks.IsChecked != true }));
            allLinks.IsChecked = book?.Focused != true;
        };
        link.Click += (_, _) => MapHint();
        mapPick.SelectionChanged += async (_, _) =>
        {
            if (updating || book == null || mapPick.SelectedIndex < 0) return;
            await GuardAsync(async () =>
            {
                await Pick(book.Rows[mapPick.SelectedIndex].Item.Id);
                CenterSelection();
            });
        };
        map.Viewport.PointerPressed += MapPressed;
        map.Viewport.PointerMoved += MapMoved;
        map.Viewport.PointerReleased += MapReleased;
        map.Viewport.PointerCaptureLost += (_, _) => StopDrag();
        map.Viewport.PointerCanceled += (_, _) => StopDrag();
        map.Viewport.DoubleTapped += async (_, e) =>
        {
            if (link.IsChecked == true || map.At(e.GetPosition(map.Viewport)) is not uint id || Lookup(id).Count < 2) return;
            e.Handled = true;
            await GuardAsync(() => Edit(new { op = "fold", id }));
        };
        var toolbar = RustyUi.Toolbar(mapPick, link, map.Tools, center, allLinks);
        return Above(new StackPanel { Spacing = 8, Children = { toolbar, mapHint } }, map.Surface);
    }

    private void MapHint()
    {
        link.Content = link.IsChecked == true ? "Cancel link" : "Link";
        mapHint.Text = link.IsChecked == true ? $"Select the prerequisite for #{selection}. Escape cancels."
            : "Drag a card onto another to move it. Drag space to pan. Arrows point to prerequisites."
              + (book?.Dense == true ? " Large map: only links touching the selection are shown. SVG includes all." :
                 book?.Focused == true ? " Only selected links shown." : "");
    }

    private void DrawMap()
    {
        if (book == null) return;
        updating = true;
        mapPick.ItemsSource = book.Rows.Select(r => $"#{r.Item.Id}  {r.Item.Title}").ToArray();
        mapPick.SelectedIndex = Array.FindIndex(book.Rows, r => r.Item.Id == selection);
        updating = false;
        link.IsEnabled = selection != null && book.Rows.Length > 1;
        allLinks.IsEnabled = !book.Dense;
        allLinks.IsChecked = !book.Focused;
        MapHint();
        map.Draw(book);
    }

    private void MapPressed(object sender, PointerRoutedEventArgs e)
    {
        if (busy || opening || dragPointer != null || !map.Viewport.CapturePointer(e.Pointer)) return;
        map.Surface.Focus(FocusState.Pointer);
        var point = e.GetCurrentPoint(map.Viewport);
        dragPointer = e.Pointer.PointerId;
        dragItem = point.Properties.IsMiddleButtonPressed || point.Properties.IsRightButtonPressed ? null : map.At(point.Position);
        origin = point.Position;
        offsets = map.Offset;
        e.Handled = true;
    }

    private void MapMoved(object sender, PointerRoutedEventArgs e)
    {
        if (dragPointer != e.Pointer.PointerId) return;
        var p = e.GetCurrentPoint(map.Viewport).Position;
        double x = p.X - origin.X, y = p.Y - origin.Y;
        if (dragItem is uint id)
        {
            if (link.IsChecked != true && map.Cards.TryGetValue(id, out var card))
            {
                card.Opacity = 0.72;
                card.RenderTransform = new TranslateTransform { X = x / map.Scale, Y = y / map.Scale };
                Canvas.SetZIndex(card, 1);
            }
        }
        else map.Pan(offsets.X + x, offsets.Y + y);
    }

    private void StopDrag()
    {
        if (dragItem is uint id && map.Cards.TryGetValue(id, out var card))
        {
            card.RenderTransform = null;
            card.Opacity = 1;
            Canvas.SetZIndex(card, 0);
        }
        dragPointer = dragItem = null;
    }

    private async void MapReleased(object sender, PointerRoutedEventArgs e)
    {
        if (dragPointer != e.Pointer.PointerId) return;
        uint? from = dragItem, target = map.At(e.GetCurrentPoint(map.Viewport).Position);
        StopDrag();
        map.Viewport.ReleasePointerCapture(e.Pointer);
        if (from is not uint id || target == null) return;
        await GuardAsync(() => target == id || link.IsChecked == true
            ? Pick(target.Value) : Edit(new { op = "move", direction = "under", id, target }));
        if (map.Scale < 0.5) CenterSelection();
    }

    private async Task Open()
    {
        if (busy || opening || exporting || hostDialog) return;
        if (await OpenFileAsync(".outline") is string path) await ReviewOutline([path]);
    }

    private void NewWorkspace()
    {
        var backup = book?.Backup;
        search.Text = findTasks.Text = "";
        filter.SelectedIndex = 0;
        map.Fit();
        GoTo(0);
        Notify(backup == null ? "Project opened." : $"Previous project backed up in {backup}", InfoBarSeverity.Success);
    }

    private FrameworkElement Projects()
    {
        format.SelectionChanged += async (_, _) =>
        {
            ResetPreview();
            if (page == 3 && !Unapplied && book != null && !busy) await GuardAsync(Preview);
        };
        var commands = new StackPanel { Spacing = 10 };
        name.Header = "Project name";
        name.MaxLength = 240;
        filename.Header = "File name";
        commands.Children.Add(Heading("Export"));
        commands.Children.Add(guidance);
        commands.Children.Add(format);
        commands.Children.Add(filename);
        commands.Children.Add(RustyUi.Toolbar(ActionButton("Preview", Preview), ActionButton("Save in folder", Export, true)));
        commands.Children.Add(Note("Exports include folded branches. Choose an unused filename without the extension."));
        commands.Children.Add(Heading("Local project"));
        commands.Children.Add(name);
        commands.Children.Add(RustyUi.Toolbar(ActionButton("Rename", RenameProject),
            ActionButton("Reset", () => { if (book != null) name.Text = book.Name; return Task.CompletedTask; })));
        commands.Children.Add(RustyUi.Toolbar(ActionButton("New…", () => NameProject(true)), ActionButton("Open copy…", Open)));
        commands.Children.Add(Note("Changes save locally. Switching projects backs up your previous work and leaves opened files unchanged."));
        commands.Children.Add(RustyUi.Inset(folderPath));
        return Split(Card(preview), Card(new ScrollViewer { Content = commands }), 325);
    }

    private void ResetPreview()
    {
        previewGeneration++;
        filename.Text = book?.Filename + (format.SelectedIndex == 1 ? "-tasks" : "");
        preview.Content = RustyUi.Empty("\uE8A5", "Review the export", "Choose a format and select Preview before saving.");
    }

    private async Task Preview()
    {
        if (Unapplied) throw new InvalidOperationException("Rename the project or reset the name before previewing.");
        int index = format.SelectedIndex;
        if (index < 0 || book == null) return;
        int revision = ++previewGeneration;
        if ((book.Rows.Length == 0 && index != 3) || (index == 1 && book.Tasks == 0))
        {
            preview.Content = RustyUi.Empty("\uE8FD", "Nothing to export",
                book.Rows.Length == 0 ? "Add a first idea before exporting." : "Turn an idea into a task before exporting a checklist.");
            return;
        }
        preview.Content = new ProgressRing { IsActive = true, Width = 40, Height = 40 };
        try
        {
            var data = await CallAsync(new { op = "preview", format = Formats[index] });
            if (revision != previewGeneration || page != 3) return;
            string size = $"{data.GetProperty("bytes").GetInt64():N0} bytes";
            if (index == 2)
            {
                var graph = data.GetProperty("map").Deserialize<Snapshot>(outlineOptions)
                    ?? throw new InvalidOperationException("The map is unavailable.");
                preview.Content = PreviewMap(graph, size);
            }
            else if (index == 3)
            {
                preview.Content = new StackPanel
                {
                    Spacing = 10, Children =
                    {
                        new TextBlock { Text = book.Name, Style = StyleFor("SectionTitle"), TextWrapping = TextWrapping.Wrap },
                        RustyUi.Toolbar(RustyUi.Badge(".outline"), RustyUi.Badge(size)),
                        Note("The editable copy includes all notes, owners, blockers and prerequisites.")
                    }
                };
            }
            else PreviewMarkdown(data.GetProperty("text").GetString() ?? "", size);
        }
        catch (Exception error) when (error is PreviewException or InvalidOperationException or JsonException)
        {
            if (revision == previewGeneration) preview.Content = new TextBlock { Text = error.Message, TextWrapping = TextWrapping.Wrap };
            throw;
        }
    }

    private async Task Export()
    {
        if (Unapplied) throw new InvalidOperationException("Rename the project or reset the name before exporting.");
        if (format.SelectedIndex >= 0) await WriteExport(Formats[format.SelectedIndex], filename.Text.Trim());
    }

    private async Task WriteExport(string kind, string file, object? draft = null)
    {
        if (book == null || busy || opening || exporting) return;
        exporting = true;
        try
        {
            if (await OpenFolderAsync() is not string folder) return;
            if (!LocalInputPaths([folder])) throw new InvalidOperationException("Choose a folder on a local drive.");
            var result = await CallAsync(new { op = "export", format = kind, folder, name = file, draft });
            Notify($"Saved {result.GetProperty("file")}.", InfoBarSeverity.Success);
        }
        finally { exporting = false; }
    }
}
