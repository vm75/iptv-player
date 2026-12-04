from textual.app import App, ComposeResult
from stalker_tui.screens.browser_screen import SearchScreen
from textual.widgets import Label

class TestApp(App):
    def compose(self):
        yield Label("Press S to search")
    def on_mount(self):
        def check_val(x):
            print("got", x)
            self.exit()
        self.push_screen(SearchScreen(), check_val)
        self.set_timer(1, lambda: self.screen.query_one("Input").action_submit())

if __name__ == "__main__":
    app = TestApp()
    app.run(headless=True)
