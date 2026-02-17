import init, { ArbitrumCheckout } from './pkg/sdk.js';

const STORAGE_KEY = 'gasless-demo-config-v2';
const USDC_BASE_UNITS = 1_000_000n;

const defaultConfig = {
    relayerUrl: 'http://127.0.0.1:3000',
    contractAddress: '',
    usdcAddress: '0x75faf114eafb1BDbe2F0316DF893fd58CE46AA4d',
    merchantAddress: '',
    bankAccountHint: 'US-0000',
};

let checkout;
let userAddress = '';
let currentQuote = null;
let currentProduct = null;
let sdkReady = false;
let previouslyFocusedElement = null;

const els = {
    connectBtn: document.getElementById('connect-btn'),
    walletInfo: document.getElementById('wallet-info'),
    userAddress: document.getElementById('user-address'),
    saveConfigBtn: document.getElementById('save-config-btn'),
    refreshDashboardBtn: document.getElementById('refresh-dashboard-btn'),
    cashoutBtn: document.getElementById('cashout-btn'),
    relayerInput: document.getElementById('cfg-relayer'),
    contractInput: document.getElementById('cfg-contract'),
    usdcInput: document.getElementById('cfg-usdc'),
    merchantInput: document.getElementById('cfg-merchant'),
    bankInput: document.getElementById('cfg-bank'),
    metricGross: document.getElementById('metric-gross'),
    metricFees: document.getElementById('metric-fees'),
    metricNet: document.getElementById('metric-net'),
    metricAvailable: document.getElementById('metric-available'),
    settlementList: document.getElementById('settlement-list'),
    cashoutList: document.getElementById('cashout-list'),
    logOutput: document.getElementById('log-output'),
    checkoutModal: document.getElementById('checkout-modal'),
    checkoutItem: document.getElementById('checkout-item'),
    checkoutGross: document.getElementById('checkout-gross'),
    checkoutFee: document.getElementById('checkout-fee'),
    checkoutNet: document.getElementById('checkout-net'),
    checkoutFeeNote: document.getElementById('checkout-fee-note'),
    cancelCheckoutBtn: document.getElementById('cancel-checkout-btn'),
    confirmCheckoutBtn: document.getElementById('confirm-checkout-btn'),
};

function loadConfig() {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) {
        return { ...defaultConfig };
    }

    try {
        return { ...defaultConfig, ...JSON.parse(raw) };
    } catch (_) {
        return { ...defaultConfig };
    }
}

function readConfigFromInputs() {
    return {
        relayerUrl: els.relayerInput.value.trim(),
        contractAddress: els.contractInput.value.trim(),
        usdcAddress: els.usdcInput.value.trim(),
        merchantAddress: els.merchantInput.value.trim(),
        bankAccountHint: els.bankInput.value.trim() || defaultConfig.bankAccountHint,
    };
}

function writeConfigToInputs(config) {
    els.relayerInput.value = config.relayerUrl;
    els.contractInput.value = config.contractAddress;
    els.usdcInput.value = config.usdcAddress;
    els.merchantInput.value = config.merchantAddress;
    els.bankInput.value = config.bankAccountHint;
}

function persistConfig(config) {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(config));
}

function getConfig() {
    return readConfigFromInputs();
}

function requireCoreConfig() {
    const config = getConfig();
    if (!config.relayerUrl || !config.contractAddress || !config.usdcAddress || !config.merchantAddress) {
        throw new Error('Set relayer URL, contract address, USDC address, and merchant address in Runtime Config.');
    }
    return config;
}

async function checkRelayerHealth() {
    const config = getConfig();
    const response = await fetch(`${config.relayerUrl}/health`);
    const text = await response.text();

    let parsed;
    try {
        parsed = JSON.parse(text);
    } catch (_) {
        throw new Error(`Relayer health check failed: ${text}`);
    }
    if (!response.ok) {
        throw new Error(parsed.error || 'Relayer health check failed');
    }
    return parsed;
}

function formatUsdc(units) {
    const value = BigInt(units || '0');
    const whole = value / USDC_BASE_UNITS;
    const fraction = (value % USDC_BASE_UNITS).toString().padStart(6, '0');
    const trimmedFraction = fraction.replace(/0+$/, '');
    const decimals = trimmedFraction.length === 0 ? '00' : trimmedFraction.slice(0, 4);
    return `${whole.toString()}.${decimals.padEnd(2, '0')} USDC`;
}

function shortAddress(address) {
    if (!address || address.length < 10) {
        return address;
    }
    return `${address.slice(0, 6)}...${address.slice(-4)}`;
}

function getModalFocusableElements() {
    return els.checkoutModal.querySelectorAll(
        'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    );
}

function setCheckoutOpen(isOpen) {
    if (isOpen) {
        previouslyFocusedElement = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        els.checkoutModal.classList.remove('hidden');
        els.checkoutModal.setAttribute('aria-hidden', 'false');
        document.body.classList.add('modal-open');
        setTimeout(() => {
            els.cancelCheckoutBtn.focus();
        }, 0);
    } else {
        els.checkoutModal.classList.add('hidden');
        els.checkoutModal.setAttribute('aria-hidden', 'true');
        document.body.classList.remove('modal-open');
        if (previouslyFocusedElement) {
            previouslyFocusedElement.focus();
        }
    }
}

function handleGlobalModalKeys(event) {
    const isOpen = !els.checkoutModal.classList.contains('hidden');
    if (!isOpen) {
        return;
    }

    if (event.key === 'Escape') {
        event.preventDefault();
        setCheckoutOpen(false);
        return;
    }

    if (event.key !== 'Tab') {
        return;
    }

    const focusable = getModalFocusableElements();
    if (focusable.length === 0) {
        event.preventDefault();
        return;
    }

    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    const active = document.activeElement;

    if (event.shiftKey && active === first) {
        event.preventDefault();
        last.focus();
        return;
    }

    if (!event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
    }
}

function log(message) {
    const stamp = new Date().toLocaleTimeString();
    els.logOutput.textContent += `[${stamp}] ${message}\n`;
    els.logOutput.scrollTop = els.logOutput.scrollHeight;
    console.log(message);
}

async function initSdkFromConfig() {
    const config = getConfig();
    checkout = new ArbitrumCheckout(config.relayerUrl, config.contractAddress, config.usdcAddress);
    log('SDK initialized');
    try {
        const health = await checkRelayerHealth();
        log(`Relayer healthy on chain ${health.chain_id}.`);
    } catch (error) {
        log(`Relayer health warning: ${String(error)}`);
    }
}

async function connectWallet() {
    if (!sdkReady) {
        return;
    }

    try {
        log('Connecting wallet...');
        const address = await checkout.connect_wallet();
        userAddress = address;
        els.connectBtn.classList.add('hidden');
        els.walletInfo.classList.remove('hidden');
        els.userAddress.textContent = `Connected: ${shortAddress(address)}`;
        log(`Wallet connected: ${address}`);
    } catch (error) {
        log(`Wallet connection failed: ${String(error)}`);
    }
}

async function fetchQuote(amount) {
    const config = requireCoreConfig();
    const response = await fetch(`${config.relayerUrl}/quote`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ amount }),
    });

    const text = await response.text();
    let parsed;
    try {
        parsed = JSON.parse(text);
    } catch (_) {
        throw new Error(`Quote request failed: ${text}`);
    }

    if (!response.ok) {
        throw new Error(parsed.error || 'Quote request failed');
    }

    return parsed;
}

async function openCheckout(productName, amount) {
    requireCoreConfig();
    currentProduct = { productName, amount };

    els.checkoutItem.textContent = productName;
    els.checkoutGross.textContent = formatUsdc(amount);
    els.checkoutFee.textContent = 'Loading...';
    els.checkoutNet.textContent = 'Loading...';
    els.checkoutFeeNote.textContent = 'Evaluating relayer fee model...';
    setCheckoutOpen(true);

    try {
        currentQuote = await fetchQuote(amount);
        els.checkoutGross.textContent = formatUsdc(currentQuote.gross_amount);
        els.checkoutFee.textContent = `${formatUsdc(currentQuote.fee_amount)} (${currentQuote.fee_bps} bps)`;
        els.checkoutNet.textContent = formatUsdc(currentQuote.net_amount);
        els.checkoutFeeNote.textContent = (currentQuote.fee_model_notes || []).join(' | ');
    } catch (error) {
        currentQuote = null;
        els.checkoutFee.textContent = 'Unavailable';
        els.checkoutNet.textContent = 'Unavailable';
        els.checkoutFeeNote.textContent = String(error);
        log(`Fee quote failed: ${String(error)}`);
    }
}

function renderSettlements(settlements) {
    if (!settlements || settlements.length === 0) {
        els.settlementList.innerHTML = '<div class="list-empty">No settlements yet.</div>';
        return;
    }

    const rows = settlements
        .slice(0, 8)
        .map((entry) => {
            return [
                '<div class="list-row">',
                `<span>${new Date(entry.created_at * 1000).toLocaleString()}</span>`,
                `<span>${formatUsdc(entry.gross_amount)} gross</span>`,
                `<span>${formatUsdc(entry.fee_amount)} fee</span>`,
                `<span>${formatUsdc(entry.net_amount)} net</span>`,
                `<span>${shortAddress(entry.payment_tx_hash)}</span>`,
                '</div>',
            ].join('');
        })
        .join('');

    els.settlementList.innerHTML = rows;
}

function renderCashouts(cashouts) {
    if (!cashouts || cashouts.length === 0) {
        els.cashoutList.innerHTML = '<div class="list-empty">No cashouts yet.</div>';
        return;
    }

    const rows = cashouts
        .slice(0, 8)
        .map((entry) => {
            return [
                '<div class="list-row">',
                `<span>${new Date(entry.created_at * 1000).toLocaleString()}</span>`,
                `<span>${formatUsdc(entry.amount)}</span>`,
                `<span>${entry.status}</span>`,
                `<span>${entry.bank_account_hint}</span>`,
                '</div>',
            ].join('');
        })
        .join('');

    els.cashoutList.innerHTML = rows;
}

async function refreshDashboard() {
    try {
        const config = requireCoreConfig();
        const response = await fetch(`${config.relayerUrl}/dashboard/${config.merchantAddress}`);
        const text = await response.text();

        let parsed;
        try {
            parsed = JSON.parse(text);
        } catch (_) {
            throw new Error(text);
        }

        if (!response.ok) {
            throw new Error(parsed.error || 'Failed to load dashboard');
        }

        els.metricGross.textContent = formatUsdc(parsed.lifetime_gross);
        els.metricFees.textContent = formatUsdc(parsed.lifetime_fees);
        els.metricNet.textContent = formatUsdc(parsed.lifetime_net);
        els.metricAvailable.textContent = formatUsdc(parsed.available_to_cashout);

        renderSettlements(parsed.settlements);
        renderCashouts(parsed.cashouts);
    } catch (error) {
        log(`Dashboard refresh failed: ${String(error)}`);
    }
}

async function submitPayment() {
    if (!userAddress) {
        throw new Error('Connect a wallet before payment.');
    }
    if (!currentProduct) {
        throw new Error('Select a product first.');
    }
    if (!currentQuote) {
        throw new Error('No fee quote available. Re-open checkout and try again.');
    }

    const config = requireCoreConfig();
    log(`Submitting gasless payment for ${currentProduct.productName}...`);
    log(`Using contract ${config.contractAddress}, USDC ${config.usdcAddress}, merchant ${config.merchantAddress}`);
    const rawResult = await checkout.checkout(userAddress, config.merchantAddress, currentProduct.amount);
    let result;
    try {
        result = JSON.parse(String(rawResult));
    } catch (_) {
        throw new Error(`Unexpected SDK checkout response: ${String(rawResult)}`);
    }
    if (result.error) {
        throw new Error(result.error);
    }

    log(`Payment tx: ${result.payment_tx_hash}`);
    log(`Merchant settlement tx: ${result.settlement_tx_hash}`);
    log(`Model fee: ${formatUsdc(result.fee_amount)} (${result.fee_bps} bps)`);
    setCheckoutOpen(false);
    await refreshDashboard();
}

async function cashout() {
    try {
        const config = requireCoreConfig();
        const response = await fetch(`${config.relayerUrl}/cashout`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
                merchant: config.merchantAddress,
                bank_account_hint: config.bankAccountHint,
            }),
        });

        const text = await response.text();
        let parsed;
        try {
            parsed = JSON.parse(text);
        } catch (_) {
            throw new Error(text);
        }

        if (!response.ok) {
            throw new Error(parsed.error || 'Cashout failed');
        }

        log(`Cashout scheduled: ${parsed.cashout_id} for ${formatUsdc(parsed.amount)}`);
        await refreshDashboard();
    } catch (error) {
        log(`Cashout failed: ${String(error)}`);
    }
}

function attachEventHandlers() {
    els.connectBtn.addEventListener('click', connectWallet);
    els.saveConfigBtn.addEventListener('click', async () => {
        const config = getConfig();
        persistConfig(config);
        await initSdkFromConfig();
        log('Runtime config saved');
        await refreshDashboard();
    });
    els.refreshDashboardBtn.addEventListener('click', refreshDashboard);
    els.cashoutBtn.addEventListener('click', cashout);
    els.cancelCheckoutBtn.addEventListener('click', () => setCheckoutOpen(false));
    els.confirmCheckoutBtn.addEventListener('click', async () => {
        try {
            await submitPayment();
        } catch (error) {
            log(`Payment failed: ${String(error)}`);
        }
    });
    document.addEventListener('keydown', handleGlobalModalKeys);

    document.querySelectorAll('.buy-btn').forEach((button) => {
        button.addEventListener('click', async () => {
            try {
                const amount = button.dataset.amount;
                const productName = button.dataset.name;
                await openCheckout(productName, amount);
            } catch (error) {
                log(String(error));
            }
        });
    });
}

async function run() {
    const config = loadConfig();
    writeConfigToInputs(config);

    await init();
    sdkReady = true;
    await initSdkFromConfig();
    attachEventHandlers();

    log('Frontend ready');
    await refreshDashboard();
}

run().catch((error) => {
    console.error(error);
    log(`Startup failed: ${String(error)}`);
});
