use bt_hci::cmd::le::LeReadLocalSupportedFeatures;
use bt_hci::controller::ControllerCmdSync;
use embassy_futures::join::join;
use embassy_time::{Duration, Timer};
use trouble_host::prelude::*;

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 2;

pub async fn run<C>(controller: C)
where
    C: Controller
        + ControllerCmdSync<LeReadLocalSupportedFeatures>
        + bt_hci::controller::ControllerCmdSync<bt_hci::cmd::le::LeConnectionRateRequest>
        + bt_hci::controller::ControllerCmdAsync<bt_hci::cmd::le::LeSubrateRequest>
        + bt_hci::controller::ControllerCmdAsync<bt_hci::cmd::le::LeSetPhy>
        + bt_hci::controller::ControllerCmdSync<bt_hci::cmd::le::LeSetDefaultRateParameters>,
{
    let address: Address = Address::random([0xff, 0x8f, 0x1b, 0x05, 0xe4, 0xff]);
    info!("Central address = {:?}", address);

    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> = HostResources::new();
    let stack = trouble_host::new(controller, &mut resources)
        .set_random_address(address)
        .build();
    let mut central = stack.central();
    let mut runner = stack.runner();

    let target: Address = Address::random([0xff, 0x8f, 0x1a, 0x05, 0xe4, 0xff]);
    let config = ConnectConfig {
        connect_params: Default::default(),
        scan_config: ScanConfig {
            filter_accept_list: &[target],
            ..Default::default()
        },
    };

    let _ = join(runner.run(), async {
        info!("[Central] Setting default connection rate parameters...");
        let default_rate_params = ConnectRateParams {
            min_connection_interval: Duration::from_micros(2500),
            max_connection_interval: Duration::from_micros(10000),
            subrate_min: 1,
            subrate_max: 2,
            max_latency: 0,
            continuation_number: 0,
            supervision_timeout: Duration::from_millis(1000),
            min_ce_length: Duration::from_micros(0),
            max_ce_length: Duration::from_micros(0),
        };
        match central
            .set_default_connection_rate_parameters(&default_rate_params)
            .await
        {
            Ok(_) => info!("[Central] Default connection rate parameters set."),
            Err(e) => error!("[Central] Failed to set default connection rate parameters: {:?}", e),
        }

        info!("[Central] Scanning for peripheral...");
        let conn = central.connect(&config).await.unwrap();
        info!("[Central] Connected! Switching to 2M PHY for shorter connection intervals...");
        match conn.set_phy(&stack, PhyKind::Le2M).await {
            Ok(_) => info!("[Central] PHY update requested."),
            Err(e) => error!("[Central] PHY update failed: {:?}", e),
        }
        // Wait for PhyUpdated event to confirm
        match conn.next().await {
            ConnectionEvent::PhyUpdated { tx_phy, rx_phy } => {
                info!("[Central] PHY updated: TX={:?}, RX={:?}", tx_phy, rx_phy);
            }
            other => warn!("[Central] Expected PhyUpdated, got {:?}", other),
        }
        info!("[Central] Waiting 1s for connection to settle...");
        Timer::after(Duration::from_secs(2)).await;

        // 2. Request shorter connection interval (2.5ms)
        info!("[Central] Requesting connection rate change to 2.5ms...");
        let rate_params = ConnectRateParams {
            min_connection_interval: Duration::from_micros(2500),
            max_connection_interval: Duration::from_micros(2500),
            subrate_min: 1,
            subrate_max: 1,
            max_latency: 0,
            continuation_number: 0,
            supervision_timeout: Duration::from_millis(1000),
            min_ce_length: Duration::from_micros(0),
            max_ce_length: Duration::from_micros(0),
        };
        match conn.request_connection_rate(&stack, &rate_params).await {
            Ok(_) => info!("[Central] Connection rate change request sent, waiting for confirmation..."),
            Err(e) => error!("[Central] Connection rate change request failed: {:?}", e),
        }
        // Wait for ConnectionRateChanged to confirm the rate was applied
        match conn.next().await {
            ConnectionEvent::ConnectionRateChanged {
                conn_interval,
                subrate_factor,
                peripheral_latency,
                continuation_number,
                supervision_timeout,
            } => {
                info!(
                    "[Central] Rate changed: interval={:?}, subrate={}, latency={}, cont={}, timeout={:?}",
                    conn_interval, subrate_factor, peripheral_latency, continuation_number, supervision_timeout
                );
            }
            other => warn!("[Central] Expected ConnectionRateChanged, got {:?}", other),
        }

        Timer::after(Duration::from_secs(2)).await;

        // 3. Request subrate factor of 2
        info!("[Central] Requesting connection subrate change (factor=2)...");
        let subrate_params = ConnSubrateParams {
            subrate_min: 2,
            subrate_max: 2,
            max_latency: 0,
            continuation_number: 0,
            supervision_timeout: Duration::from_millis(1000),
        };
        match conn.request_connection_subrate(&stack, &subrate_params).await {
            Ok(_) => info!("[Central] Connection subrate change request sent, waiting for confirmation..."),
            Err(e) => error!("[Central] Connection subrate change request failed: {:?}", e),
        }
        // Wait for ConnectionSubrateChanged to confirm
        match conn.next().await {
            ConnectionEvent::ConnectionSubrateChanged {
                subrate_factor,
                peripheral_latency,
                continuation_number,
                supervision_timeout,
            } => {
                info!(
                    "[Central] Subrate changed: factor={}, latency={}, cont={}, timeout={:?}",
                    subrate_factor, peripheral_latency, continuation_number, supervision_timeout
                );
            }
            other => warn!("[Central] Expected ConnectionSubrateChanged, got {:?}", other),
        }

        loop {
            Timer::after(Duration::from_secs(60)).await;
        }
    })
    .await;
}
