workspace.windowAdded.connect((window) => print(`added ${window.pid} ${Date.now()}`));
workspace.windowRemoved.connect((window) => print(`removed ${window.pid} ${Date.now()}`));
