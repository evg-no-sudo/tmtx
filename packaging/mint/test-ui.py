import os,subprocess as sp,time,tempfile,sys
from pathlib import Path
p=Path(__file__).resolve().parents[2]
os.chdir(p)
rev=int(sys.argv[1])
if rev<1: raise ValueError('invalid revision')
base=['bwrap','--unshare-all','--die-with-parent','--new-session','--cap-drop','ALL','--dev','/dev','--proc','/proc','--tmpfs','/home','--dir','/home/test','--symlink','usr/bin','/bin','--symlink','usr/lib','/lib','--symlink','usr/lib64','/lib64','--clearenv','--setenv','HOME','/home/test','--setenv','LANG','C.UTF-8','--setenv','XDG_RUNTIME_DIR','/run/test','--setenv','LIBGL_ALWAYS_SOFTWARE','1']
with tempfile.TemporaryDirectory() as work:
    d=Path(work)
    (d/'tmp/.X11-unix').mkdir(parents=True)
    (d/'run').mkdir(mode=0o700)
    (d/'passwd').write_text('test:x:1000:1000::/home/test:/bin/sh\n')
    base+=['--bind',str(d/'tmp'),'/tmp','--bind',str(d/'run'),'/run/test','--ro-bind',str(d/'passwd'),'/etc/passwd','--chdir','/home/test']
    disp=['--setenv','DISPLAY',':19']
    wd='/weston/lib/x86_64-linux-gnu'
    host=base+disp+['--ro-bind','/usr','/usr','--ro-bind','/etc/fonts','/etc/fonts','--ro-bind',str(p/'tools/screen/usr'),'/screen','--ro-bind',str(p/'deps/weston/usr'),'/weston','--setenv','PATH','/screen/bin:/usr/bin','--setenv','LD_LIBRARY_PATH','/screen/lib/x86_64-linux-gnu']
    x=sp.Popen(host+['/bin/sh','-c',"""Xvfb :19 -screen 0 1120x820x24 -nolisten tcp -noreset -ac &
sleep 1
export LD_LIBRARY_PATH=/weston/lib/x86_64-linux-gnu:/weston/lib/x86_64-linux-gnu/weston
export WESTON_MODULE_MAP=x11-backend.so=/weston/lib/x86_64-linux-gnu/libweston-13/x11-backend.so
/weston/bin/weston --backend=x11-backend.so --shell=/weston/lib/x86_64-linux-gnu/weston/kiosk-shell.so --renderer=pixman --socket=wayland-test --width=1120 --height=820 --no-config --idle-time=0 &
wp=$!
while [ ! -f /tmp/no-wayland ]; do sleep 0.3; done
kill "$wp"
wait
"""],stderr=open('deps/mint-weston.log','w'))
    time.sleep(2.5)
    try:
        for mode in ('wayland','x11'):
            if mode=='x11':
                (d/'tmp/no-wayland').touch();time.sleep(.6)
            for suite,v in [('noble','24.04'),('resolute','26.04')]:
                root=p/'deps'/suite/'root'
                pkg=p/'release/rust'/f'tmtx-rust-preview_0.1.0-{rev}-ubuntu{v}_amd64.deb'
                folder=d/suite
                if not folder.exists():
                    sp.run(['dpkg-deb','-R',pkg,folder],check=True)
                    sp.run(['md5sum','--quiet','-c','DEBIAN/md5sums'],cwd=folder,check=True)
                bind=base+['--ro-bind',str(root/'usr/lib/x86_64-linux-gnu'),'/usr/lib/x86_64-linux-gnu','--ro-bind',str(root/'usr/lib64'),'/usr/lib64','--ro-bind',str(root/'usr/share'),'/usr/share','--ro-bind',str(root/'etc/fonts'),'/etc/fonts','--ro-bind',str(folder/'usr/bin/tmtx-rust-preview'),'/app/tmtx-rust-preview','--ro-bind',str(folder/'usr/lib/tmtx-rust-preview'),'/usr/lib/tmtx-rust-preview']
                opts=disp if mode=='x11' else ['--setenv','WAYLAND_DISPLAY','wayland-test']
                app=sp.Popen(bind+opts+['/app/tmtx-rust-preview'])
                try:
                    time.sleep(3)
                    if app.poll() is not None: raise RuntimeError(f'{suite} {mode}: {app.returncode}')
                    if mode=='x11':
                        desktop=folder/'usr/share/applications/tmtx-rust-preview.desktop'
                        wm=sp.check_output(host+['/usr/bin/xprop','-name','TMTX','WM_CLASS'],text=True)
                        if (f'StartupWMClass={desktop.stem}' not in desktop.read_text().splitlines()
                            or f'"{desktop.stem}", "{desktop.stem}"' not in wm):
                            raise RuntimeError(f'{suite}: {wm.strip()} does not match {desktop.name}')
                    print(suite,mode,'OK',flush=True)
                    sp.run(host+['/usr/bin/python3','-c',f"from PIL import ImageGrab; im=ImageGrab.grab(xdisplay=':19'); im.save('/tmp/{suite}-{mode}.png'); assert len(set(im.getdata()))>100"],check=True)
                    (p/'deps'/f'{suite}-{mode}.png').write_bytes((d/'tmp'/f'{suite}-{mode}.png').read_bytes())
                finally:
                    app.terminate();app.wait()
    finally:
        x.terminate();x.wait()
