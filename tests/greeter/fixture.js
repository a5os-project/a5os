import AccountsService from 'gi://AccountsService';
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import {AuthPrompt} from 'resource:///org/gnome/shell/gdm/authPrompt.js';
import {LoginDialog} from 'resource:///org/gnome/shell/gdm/loginDialog.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as Signals from 'resource:///org/gnome/shell/misc/signals.js';
const fixture={
    is_loaded:true,locked:false,
    get_user_name:()=> 'fixture',
    get_real_name:()=> 'Alex',
    get_icon_file:()=> null,
    is_logged_in:()=>false, is_local_account:()=>true,is_system_account:()=>false,connectObject(){},
};
const multi=GLib.getenv('MULTI')==='1';
const users={is_loaded:true, list_users:()=>multi?[fixture,{...fixture,get_real_name:()=> 'Morgan', get_user_name:()=> 'other',
    get_icon_file:()=> GLib.getenv('SRC') + '/backgrounds/a5os/horizon-day.jpg'}]:[fixture],connectObject(){}};
class Verifier extends Signals.EventEmitter {
    needsUsername(){return true;}
    cancelRequested(){return false;}
    reset(){}
    cancel(){}
    clear(){}
    destroy(){}
    async begin(name,hold){
        print('PREVIEW selected',name);
        if(name!=='fixture') throw new Error('Expected only the fake profile');
        hold?.release();
        GLib.idle_add_once(GLib.PRIORITY_DEFAULT,()=>this.emit('ask-question', {
            serviceName:'fixture',question:'Password:',secret:true,answerHandler:()=>{},
        }));
    }
}
function checkNameOnly(widget) {
    const [width, height] = widget._avatar.get_transformed_size();
    if ((width > 0 && height > 0) || !widget._label.mapped || !widget._label.width)
        throw new Error('Expected the account name without a portrait');
}

async function capture(name) {
    const d = Main.screenShield?._dialog;
    if (name === 'prompt') {
        checkNameOnly(d._authPrompt._userWell.child);
        if (!d._authPrompt.contains(global.stage.key_focus))
            throw new Error('Missing keyboard focus on sign-in');
    } else {
        for (const user of users.list_users())
            checkNameOnly(d._userList.getItemFromUserName(user.get_user_name())._userWidget);
    }
    print('PREVIEW login state',d?._userListLoaded,d?._userName,d?._authPrompt.visible,d?._userSelectionBox.visible);
    let stream = Gio.File.new_for_path(GLib.getenv('OUT')+'/'+name+'.png').replace(null,false,Gio.FileCreateFlags.NONE,null);
    await new Shell.Screenshot().screenshot(false,stream);
    stream.close(null);
    print('PREVIEW done '+name);
}
export default class Fixture extends Extension {
    enable() {
        if(GLib.getenv('GDM_GREETER_TEST')!=='1' || GLib.getenv('DBUS_SYSTEM_BUS_ADDRESS') !== GLib.getenv('DBUS_SESSION_BUS_ADDRESS')) throw new Error('not private');
        print('PREVIEW starting',Main.sessionMode.currentMode,!!Main.screenShield);
        AuthPrompt.prototype._createUserVerifier=()=>new Verifier();
        LoginDialog.prototype._getGreeterSessionProxy=()=>{};
        LoginDialog.prototype._updateSessions=()=>{};
        AccountsService.UserManager.get_default=()=>users;
        const prev=LoginDialog.prototype._init;
        LoginDialog.prototype._init=function(...args) {
            print('PREVIEW constructed');
            prev.apply(this,args);
            this._userManager=users;
        };
        GLib.timeout_add_once(GLib.PRIORITY_DEFAULT,3000,async()=>{
            const d=Main.screenShield?._dialog;
            if(multi) {
                if(d._userList.numItems()!==2 || d._authPrompt.visible || !d._userSelectionBox.visible) throw new Error('Two-user chooser failed');
                await capture('chooser');
                return;
            }
            if(d._userName!=='fixture' || !d._authPrompt.visible || d._userSelectionBox.visible) throw new Error('Single-user selection failed');
            if (d._authPrompt.cancelButton.opacity || d._authPrompt.cancelButton.reactive) throw new Error('Back visible');
            await capture('prompt');
            d?._authPrompt.cancel();
            GLib.timeout_add_once(GLib.PRIORITY_DEFAULT,850,()=>{
                if(d._authPrompt.visible || !d._userSelectionBox.visible) throw new Error('Cancellation failed');
                capture('chooser').catch(logError);
            });
        });
    }
    disable(){}
}
