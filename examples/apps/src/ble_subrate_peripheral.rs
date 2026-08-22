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
        + bt_hci::controller::ControllerCmdAsync<bt_hci::cmd::le::LeSetPhy>,
{
    let address: Address = Address::random([0xff, 0x8f, 0x1a, 0x05, 0xe4, 0xff]);
    info!("Peripheral address = {:?}", address);

    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> = HostResources::new();
    let stack = trouble_host::new(controller, &mut resources)
        .set_random_address(address)
        .build();
    let mut peripheral = stack.peripheral();
    let mut runner = stack.runner();

    let mut adv_data = [0; 31];
    let adv_data_len = AdStructure::encode_slice(
        &[AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED)],
        &mut adv_data[..],
    )
    .unwrap();

    let mut scan_data = [0; 31];
    let scan_data_len =
        AdStructure::encode_slice(&[AdStructure::CompleteLocalName(b"Subrate")], &mut scan_data[..]).unwrap();

    let _ = join(runner.run(), async {
        info!("[Peripheral] Advertising, waiting for connection...");
        let advertiser = peripheral
            .advertise(
                &Default::default(),
                Advertisement::ConnectableScannableUndirected {
                    adv_data: &adv_data[..adv_data_len],
                    scan_data: &scan_data[..scan_data_len],
                },
            )
            .await
            .unwrap();
        let conn = advertiser.accept().await.unwrap();
        info!("[Peripheral] Connected! Switching to 2M PHY for shorter connection intervals...");
        match conn.set_phy(&stack, PhyKind::Le2M).await {
            Ok(_) => info!("[Peripheral] PHY update requested."),
            Err(e) => error!("[Peripheral] PHY update failed: {:?}", e),
        }
        match conn.next().await {
            ConnectionEvent::PhyUpdated { tx_phy, rx_phy } => {
                info!("[Peripheral] PHY updated: TX={:?}, RX={:?}", tx_phy, rx_phy);
            }
            other => warn!("[Peripheral] Expected PhyUpdated, got {:?}", other),
        }
        match conn.next().await {
            ConnectionEvent::ConnectionRateChanged {
                conn_interval,
                subrate_factor,
                peripheral_latency,
                continuation_number,
                supervision_timeout,
            } => {
                info!(
                    "[Peripheral] Rate changed: interval={:?}, subrate={}, latency={}, cont={}, timeout={:?}",
                    conn_interval, subrate_factor, peripheral_latency, continuation_number, supervision_timeout
                );
            }
            other => warn!("[Peripheral] Expected ConnectionRateChanged, got {:?}", other),
        }
        match conn.next().await {
            ConnectionEvent::ConnectionSubrateChanged {
                subrate_factor,
                peripheral_latency,
                continuation_number,
                supervision_timeout,
            } => {
                info!(
                    "[Peripheral] Subrate changed: factor={}, latency={}, cont={}, timeout={:?}",
                    subrate_factor, peripheral_latency, continuation_number, supervision_timeout
                );
            }
            other => warn!("[Peripheral] Expected ConnectionSubrateChanged, got {:?}", other),
        }

        info!("[Peripheral] Waiting 5s for central to request rate first...");
        Timer::after(Duration::from_secs(5)).await;

        // 2. Request a different connection interval (5ms) to show an actual change
        info!("[Peripheral] Requesting connection rate change to 5ms...");
        let rate_params = ConnectRateParams {
            min_connection_interval: Duration::from_micros(2500),
            max_connection_interval: Duration::from_micros(2500),
            subrate_min: 4,
            subrate_max: 4,
            max_latency: 0,
            continuation_number: 0,
            supervision_timeout: Duration::from_millis(1000),
            min_ce_length: Duration::from_micros(0),
            max_ce_length: Duration::from_micros(0),
        };
        match conn.request_connection_rate(&stack, &rate_params).await {
            Ok(_) => info!("[Peripheral] Connection rate change request sent, waiting for confirmation..."),
            Err(e) => error!("[Peripheral] Connection rate change request failed: {:?}", e),
        }
        match conn.next().await {
            ConnectionEvent::ConnectionRateChanged {
                conn_interval,
                subrate_factor,
                peripheral_latency,
                continuation_number,
                supervision_timeout,
            } => {
                info!(
                    "[Peripheral] Rate changed: interval={:?}, subrate={}, latency={}, cont={}, timeout={:?}",
                    conn_interval, subrate_factor, peripheral_latency, continuation_number, supervision_timeout
                );
            }
            other => warn!("[Peripheral] Expected ConnectionRateChanged, got {:?}", other),
        }

        Timer::after(Duration::from_secs(2)).await;

        // 3. Request subrate factor of 2
        info!("[Peripheral] Requesting connection subrate change (factor=2)...");
        let subrate_params = ConnSubrateParams {
            subrate_min: 2,
            subrate_max: 2,
            max_latency: 0,
            continuation_number: 0,
            supervision_timeout: Duration::from_millis(1000),
        };
        match conn.request_connection_subrate(&stack, &subrate_params).await {
            Ok(_) => info!("[Peripheral] Connection subrate change request sent, waiting for confirmation..."),
            Err(e) => error!("[Peripheral] Connection subrate change request failed: {:?}", e),
        }
        match conn.next().await {
            ConnectionEvent::ConnectionSubrateChanged {
                subrate_factor,
                peripheral_latency,
                continuation_number,
                supervision_timeout,
            } => {
                info!(
                    "[Peripheral] Subrate changed: factor={}, latency={}, cont={}, timeout={:?}",
                    subrate_factor, peripheral_latency, continuation_number, supervision_timeout
                );
            }
            other => warn!("[Peripheral] Expected ConnectionSubrateChanged, got {:?}", other),
        }

        loop {
            Timer::after(Duration::from_secs(60)).await;
        }
    })
    .await;
}
