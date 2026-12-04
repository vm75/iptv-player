from textual.app import App, ComposeResult
from textual.widgets import ListView, ListItem, Label
from textual.containers import Vertical
import asyncio

class TestApp(App):
    def compose(self) -> ComposeResult:
        with Vertical():
            yield ListView(id="list")

    async def on_mount(self):
        lst = self.query_one("#list", ListView)
        for i in range(5):
            await lst.append(ListItem(Label(f"Item {i}")))
        self.set_timer(1, self.do_clear_append)

    def do_clear_append(self):
        lst = self.query_one("#list", ListView)
        lst.clear()
        for i in range(5, 10):
            lst.append(ListItem(Label(f"New Item {i}")))

if __name__ == "__main__":
    app = TestApp()
    app.run()
