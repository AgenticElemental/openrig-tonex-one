package fun.askit.openrig.blepedal;

import android.Manifest;
import android.app.Activity;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattServer;
import android.bluetooth.BluetoothGattServerCallback;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.bluetooth.le.AdvertiseCallback;
import android.bluetooth.le.AdvertiseData;
import android.bluetooth.le.AdvertiseSettings;
import android.bluetooth.le.BluetoothLeAdvertiser;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelUuid;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.UUID;

/**
 * A test pedal: four footswitches sent as Bluetooth LE MIDI, so a phone can stand in for a
 * Bluetooth MIDI footswitch (such as an M-VAVE Chocolate) while a host app's Bluetooth MIDI side
 * is developed. The phone advertises the standard BLE MIDI service as a peripheral; the host
 * (the tablet) scans, connects and subscribes, and every press goes out as a notification.
 *
 * <p>Modes: CC 20-23 (127 on press, 0 on release), Program 1-4 (on press), Notes 60-63 (on and
 * off). Channel 1. MIDI the host sends back (lights) is shown, not interpreted.
 *
 * <p>Echo: when on, every packet the host writes is sent straight back to it unchanged as a
 * notification, so the host can time the round trip on its own clock (latency tests).
 */
public class PedalActivity extends Activity {
    /** BLE MIDI service and its one characteristic (MIDI over Bluetooth LE spec). */
    static final UUID MIDI_SERVICE = UUID.fromString("03B80E5A-EDE8-4B33-A751-6CE34EC4C700");
    static final UUID MIDI_IO = UUID.fromString("7772E5DB-3868-4112-A1A9-F2669D106BF3");
    static final UUID CCCD = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb");

    static final int BG = Color.rgb(0x12, 0x15, 0x1A);
    static final int PANEL = Color.rgb(0x1C, 0x21, 0x29);
    static final int LINE = Color.rgb(0x2C, 0x33, 0x3E);
    static final int TEXT = Color.rgb(0xE6, 0xEA, 0xF0);
    static final int DIM = Color.rgb(0x8A, 0x94, 0xA3);
    static final int CYAN = Color.rgb(0x22, 0xC3, 0xE6);
    static final int AMBER = Color.rgb(0xF2, 0xB2, 0x3A);

    enum Mode { CC, PROGRAM, NOTE }

    private BluetoothManager manager;
    private BluetoothGattServer server;
    private BluetoothLeAdvertiser advertiser;
    private BluetoothGattCharacteristic io;
    private final Set<BluetoothDevice> subscribed = Collections.synchronizedSet(new HashSet<>());
    private final List<String> connected = Collections.synchronizedList(new ArrayList<>());
    private boolean advertising;
    private Mode mode = Mode.CC;
    /** Send every packet the host writes straight back to it (round-trip latency tests). */
    private volatile boolean echo;
    private final java.util.concurrent.atomic.AtomicInteger echoed = new java.util.concurrent.atomic.AtomicInteger();
    private Button echoButton;
    private final List<Button> modeButtons = new ArrayList<>();

    private TextView status;
    private TextView sent;
    private TextView received;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        getWindow().setStatusBarColor(BG);
        getWindow().setNavigationBarColor(BG);
        setContentView(buildUi());
        manager = (BluetoothManager) getSystemService(BLUETOOTH_SERVICE);
        start();
    }

    @Override
    protected void onDestroy() {
        stop();
        super.onDestroy();
    }

    // --- Bluetooth --------------------------------------------------------------------------

    private String[] missingPermissions() {
        List<String> need = new ArrayList<>();
        if (Build.VERSION.SDK_INT >= 31) {
            for (String p : new String[] {Manifest.permission.BLUETOOTH_ADVERTISE, Manifest.permission.BLUETOOTH_CONNECT}) {
                if (checkSelfPermission(p) != PackageManager.PERMISSION_GRANTED) need.add(p);
            }
        }
        return need.toArray(new String[0]);
    }

    private void start() {
        String[] need = missingPermissions();
        if (need.length > 0) {
            setStatus("Allow \"Nearby devices\" so the phone can act as a Bluetooth pedal", AMBER);
            requestPermissions(need, 1);
            return;
        }
        BluetoothAdapter adapter = manager == null ? null : manager.getAdapter();
        if (adapter == null) {
            setStatus("This phone has no Bluetooth", AMBER);
            return;
        }
        if (!adapter.isEnabled()) {
            setStatus("Turn Bluetooth on", AMBER);
            startActivityForResult(new Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE), 2);
            return;
        }
        if (!adapter.isMultipleAdvertisementSupported() || adapter.getBluetoothLeAdvertiser() == null) {
            setStatus("This phone can't advertise as a Bluetooth LE device (no peripheral mode)", AMBER);
            return;
        }
        openServer();
        advertise(adapter);
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] perms, int[] results) {
        if (missingPermissions().length == 0) start();
        else setStatus("Without \"Nearby devices\" the phone can't act as a Bluetooth pedal", AMBER);
    }

    @Override
    protected void onActivityResult(int code, int result, Intent data) {
        if (code == 2) start();
    }

    private void openServer() {
        if (server != null) return;
        server = manager.openGattServer(this, gattCallback);
        if (server == null) {
            setStatus("Couldn't open the Bluetooth GATT server", AMBER);
            return;
        }
        io = new BluetoothGattCharacteristic(MIDI_IO,
                BluetoothGattCharacteristic.PROPERTY_READ
                        | BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE
                        | BluetoothGattCharacteristic.PROPERTY_NOTIFY,
                BluetoothGattCharacteristic.PERMISSION_READ | BluetoothGattCharacteristic.PERMISSION_WRITE);
        io.addDescriptor(new BluetoothGattDescriptor(CCCD,
                BluetoothGattDescriptor.PERMISSION_READ | BluetoothGattDescriptor.PERMISSION_WRITE));
        BluetoothGattService service = new BluetoothGattService(MIDI_SERVICE, BluetoothGattService.SERVICE_TYPE_PRIMARY);
        service.addCharacteristic(io);
        server.addService(service);
    }

    private void advertise(BluetoothAdapter adapter) {
        if (advertising) return;
        advertiser = adapter.getBluetoothLeAdvertiser();
        AdvertiseSettings settings = new AdvertiseSettings.Builder()
                .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_LOW_LATENCY)
                .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_MEDIUM)
                .setConnectable(true)
                .build();
        // The 128-bit service UUID fills most of the 31-byte packet: the name goes in the scan reply.
        AdvertiseData data = new AdvertiseData.Builder().addServiceUuid(new ParcelUuid(MIDI_SERVICE)).build();
        AdvertiseData reply = new AdvertiseData.Builder().setIncludeDeviceName(true).build();
        advertiser.startAdvertising(settings, data, reply, advertiseCallback);
    }

    private void stop() {
        try {
            if (advertiser != null && advertising) advertiser.stopAdvertising(advertiseCallback);
        } catch (SecurityException ignored) {
        }
        advertising = false;
        try {
            if (server != null) server.close();
        } catch (SecurityException ignored) {
        }
        server = null;
    }

    private final AdvertiseCallback advertiseCallback = new AdvertiseCallback() {
        @Override
        public void onStartSuccess(AdvertiseSettings settingsInEffect) {
            advertising = true;
            refreshStatus();
        }

        @Override
        public void onStartFailure(int errorCode) {
            advertising = false;
            setStatus("Couldn't start advertising (error " + errorCode + ")", AMBER);
        }
    };

    private final BluetoothGattServerCallback gattCallback = new BluetoothGattServerCallback() {
        @Override
        public void onConnectionStateChange(BluetoothDevice device, int st, int newState) {
            String name = describe(device);
            if (newState == BluetoothProfile.STATE_CONNECTED) {
                if (!connected.contains(name)) connected.add(name);
            } else {
                connected.remove(name);
                subscribed.remove(device);
            }
            runOnUiThread(PedalActivity.this::refreshStatus);
        }

        @Override
        public void onCharacteristicReadRequest(BluetoothDevice device, int requestId, int offset, BluetoothGattCharacteristic c) {
            // The spec: a read of the MIDI characteristic returns no payload.
            server.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, 0, new byte[0]);
        }

        @Override
        public void onCharacteristicWriteRequest(BluetoothDevice device, int requestId, BluetoothGattCharacteristic c,
                boolean preparedWrite, boolean responseNeeded, int offset, byte[] value) {
            if (responseNeeded) server.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, 0, null);
            if (echo && value != null && subscribed.contains(device)) {
                // Straight back from this callback: no UI work per packet, so the timing is the radio's.
                notifyHost(device, value);
                int n = echoed.incrementAndGet();
                if (n % 25 == 1) runOnUiThread(() -> received.setText("Echoed " + echoed.get() + " packets back to " + describe(device)));
                return;
            }
            final String text = "From " + describe(device) + ": " + hex(value);
            runOnUiThread(() -> received.setText(text));
        }

        @Override
        public void onDescriptorReadRequest(BluetoothDevice device, int requestId, int offset, BluetoothGattDescriptor d) {
            byte[] v = subscribed.contains(device) ? BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
                    : BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE;
            server.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, 0, v);
        }

        @Override
        public void onDescriptorWriteRequest(BluetoothDevice device, int requestId, BluetoothGattDescriptor d,
                boolean preparedWrite, boolean responseNeeded, int offset, byte[] value) {
            if (CCCD.equals(d.getUuid()) && value != null && value.length >= 1) {
                if ((value[0] & 0x01) != 0) subscribed.add(device);
                else subscribed.remove(device);
            }
            if (responseNeeded) server.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, 0, null);
            runOnUiThread(PedalActivity.this::refreshStatus);
        }
    };

    private String describe(BluetoothDevice d) {
        try {
            String n = d.getName();
            return n != null && !n.isEmpty() ? n : d.getAddress();
        } catch (SecurityException e) {
            return d.getAddress();
        }
    }

    /** Sends one MIDI message as a BLE MIDI packet (header + timestamp + message) to every subscriber. */
    private void send(byte[] midi, String label) {
        int ts = (int) (SystemClock.uptimeMillis() & 0x1FFF);
        byte[] packet = new byte[midi.length + 2];
        packet[0] = (byte) (0x80 | ((ts >> 7) & 0x3F));
        packet[1] = (byte) (0x80 | (ts & 0x7F));
        System.arraycopy(midi, 0, packet, 2, midi.length);
        BluetoothDevice[] targets;
        synchronized (subscribed) {
            targets = subscribed.toArray(new BluetoothDevice[0]);
        }
        int delivered = 0;
        for (BluetoothDevice d : targets) {
            if (notifyHost(d, packet)) delivered++;
        }
        sent.setText(label + "   " + hex(midi) + (targets.length == 0 ? "   (no host subscribed)" : "   → " + delivered + " host" + (delivered == 1 ? "" : "s")));
    }

    /** One notification of {@code packet} to {@code d}. */
    private boolean notifyHost(BluetoothDevice d, byte[] packet) {
        try {
            if (Build.VERSION.SDK_INT >= 33) {
                return server.notifyCharacteristicChanged(d, io, false, packet) == BluetoothGatt.GATT_SUCCESS;
            }
            synchronized (io) {
                io.setValue(packet);
                return server.notifyCharacteristicChanged(d, io, false);
            }
        } catch (SecurityException e) {
            return false;
        }
    }

    private void paintEcho() {
        echoButton.setText(echo ? "Echo on: sending back what the host writes" : "Echo off");
        echoButton.setTextColor(echo ? BG : TEXT);
        echoButton.setBackground(box(echo ? AMBER : PANEL, echo ? AMBER : LINE, 8));
    }

    private void press(int index, boolean down) {
        switch (mode) {
            case CC:
                send(new byte[] {(byte) 0xB0, (byte) (20 + index), (byte) (down ? 127 : 0)},
                        "CC " + (20 + index) + (down ? " on" : " off"));
                break;
            case PROGRAM:
                if (down) send(new byte[] {(byte) 0xC0, (byte) index}, "Program " + (index + 1));
                break;
            case NOTE:
                send(down ? new byte[] {(byte) 0x90, (byte) (60 + index), 100} : new byte[] {(byte) 0x80, (byte) (60 + index), 0},
                        "Note " + (60 + index) + (down ? " on" : " off"));
                break;
        }
    }

    private void refreshStatus() {
        if (server == null) return;
        if (!connected.isEmpty()) {
            boolean sub = !subscribed.isEmpty();
            setStatus("Connected to " + String.join(", ", connected) + (sub ? "" : " (waiting for it to subscribe)"), sub ? CYAN : AMBER);
        } else if (advertising) {
            setStatus("Advertising as a Bluetooth MIDI pedal: connect from the host", TEXT);
        }
    }

    private void setStatus(String text, int color) {
        runOnUiThread(() -> {
            status.setText(text);
            status.setTextColor(color);
        });
    }

    static String hex(byte[] b) {
        if (b == null) return "";
        StringBuilder s = new StringBuilder();
        for (byte x : b) s.append(String.format("%02X ", x & 0xFF));
        return s.toString().trim();
    }

    // --- UI ---------------------------------------------------------------------------------

    private int dp(float v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }

    private GradientDrawable box(int fill, int stroke, float radius) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill);
        g.setCornerRadius(dp(radius));
        g.setStroke(dp(1), stroke);
        return g;
    }

    private TextView text(String s, float sp, int color) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(sp);
        t.setTextColor(color);
        return t;
    }

    private View buildUi() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(BG);
        root.setPadding(dp(16), dp(16), dp(16), dp(16));

        TextView title = text("OpenRig test pedal", 22, TEXT);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(title);
        root.addView(text("Bluetooth MIDI footswitch for testing — by askit.fun", 13, DIM));

        status = text("Starting…", 15, TEXT);
        status.setPadding(0, dp(12), 0, dp(12));
        root.addView(status);

        LinearLayout modes = new LinearLayout(this);
        modes.setOrientation(LinearLayout.HORIZONTAL);
        String[] labels = {"CC 20-23", "Program 1-4", "Notes 60-63"};
        Mode[] values = {Mode.CC, Mode.PROGRAM, Mode.NOTE};
        for (int i = 0; i < 3; i++) {
            final Mode m = values[i];
            Button b = new Button(this);
            b.setText(labels[i]);
            b.setAllCaps(false);
            b.setOnClickListener(v -> {
                mode = m;
                paintModes();
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, dp(48), 1f);
            lp.setMargins(i == 0 ? 0 : dp(6), 0, 0, 0);
            modes.addView(b, lp);
            modeButtons.add(b);
        }
        paintModes();
        root.addView(modes);

        echoButton = new Button(this);
        echoButton.setAllCaps(false);
        echoButton.setOnClickListener(v -> {
            echo = !echo;
            echoed.set(0);
            paintEcho();
        });
        paintEcho();
        LinearLayout.LayoutParams echoLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(44));
        echoLp.setMargins(0, dp(8), 0, 0);
        root.addView(echoButton, echoLp);

        LinearLayout grid = new LinearLayout(this);
        grid.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams gridLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f);
        gridLp.setMargins(0, dp(14), 0, dp(14));
        for (int row = 0; row < 2; row++) {
            LinearLayout r = new LinearLayout(this);
            r.setOrientation(LinearLayout.HORIZONTAL);
            for (int col = 0; col < 2; col++) {
                r.addView(footswitch(row * 2 + col), cell(col == 0 ? 0 : dp(10), row == 0 ? 0 : dp(10)));
            }
            grid.addView(r, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        }
        root.addView(grid, gridLp);

        sent = text("Nothing sent yet", 14, DIM);
        root.addView(sent);
        received = text("Nothing received yet", 14, DIM);
        received.setPadding(0, dp(4), 0, 0);
        root.addView(received);
        return root;
    }

    private LinearLayout.LayoutParams cell(int left, int top) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f);
        lp.setMargins(left, top, 0, 0);
        return lp;
    }

    private View footswitch(int index) {
        TextView v = text(String.valueOf((char) ('A' + index)), 44, TEXT);
        v.setGravity(Gravity.CENTER);
        v.setTypeface(Typeface.DEFAULT_BOLD);
        v.setBackground(box(PANEL, LINE, 18));
        v.setOnTouchListener((view, e) -> {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    view.setBackground(box(Color.rgb(0x13, 0x3A, 0x45), CYAN, 18));
                    press(index, true);
                    return true;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    view.setBackground(box(PANEL, LINE, 18));
                    press(index, false);
                    return true;
                default:
                    return true;
            }
        });
        return v;
    }

    private void paintModes() {
        Mode[] values = {Mode.CC, Mode.PROGRAM, Mode.NOTE};
        for (int i = 0; i < modeButtons.size(); i++) {
            boolean on = values[i] == mode;
            Button b = modeButtons.get(i);
            b.setBackground(box(on ? Color.rgb(0x13, 0x3A, 0x45) : PANEL, on ? CYAN : LINE, 10));
            b.setTextColor(on ? CYAN : TEXT);
        }
    }
}
