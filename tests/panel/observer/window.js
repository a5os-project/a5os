import Gtk from 'gi://Gtk?version=4.0';

const app = new Gtk.Application({application_id: 'org.a5os.PanelFixture'});
app.connect('activate', () => {
    const window = new Gtk.ApplicationWindow({
        application: app,
        title: 'Panel fixture',
        default_width: 440,
        default_height: 280,
    });
    window.present();
});
app.run([]);
